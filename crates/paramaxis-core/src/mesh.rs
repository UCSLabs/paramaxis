//! Solids of any shape, as corners and the flat faces between them. They come
//! from other programs, and stay as they are.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::slab::signed_area;
use crate::{Error, Loop, Point2, Result};

type Corner = [f64; 3];
/// An outline, and then any holes in it, by the numbers of their corners.
pub type Face = Vec<Vec<u32>>;

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(try_from = "Unchecked")]
pub struct Mesh {
    points: Vec<Corner>,
    /// Anticlockwise as seen from outside, and holes the other way.
    faces: Vec<Face>,
}

#[derive(Deserialize)]
struct Unchecked {
    points: Vec<Corner>,
    faces: Vec<Face>,
}

impl TryFrom<Unchecked> for Mesh {
    type Error = Error;

    fn try_from(from: Unchecked) -> Result<Self> {
        Self::new(from.points, from.faces)
    }
}

fn minus(a: Corner, b: Corner) -> Corner {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: Corner, b: Corner) -> Corner {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: Corner, b: Corner) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl Mesh {
    pub fn new(points: Vec<Corner>, faces: Vec<Face>) -> Result<Self> {
        let is_there = |i: &u32| (*i as usize) < points.len();
        let sound = |face: &Face| {
            !face.is_empty() && face.iter().all(|l| l.len() >= 3 && l.iter().all(is_there))
        };
        let finite = points.iter().flatten().all(|v| v.is_finite());
        match finite && !faces.is_empty() && faces.iter().all(sound) {
            true => Ok(Self { points, faces }),
            false => Err(Error::InvalidValue("the shape has faces missing".into())),
        }
    }

    pub fn points(&self) -> &[Corner] {
        &self.points
    }

    pub fn faces(&self) -> &[Face] {
        &self.faces
    }

    /// Twice its area, along the way that a face faces.
    pub fn normal(&self, face: &Face) -> Corner {
        let from = self.points[face[0][0] as usize];
        let at = |i: u32| minus(self.points[i as usize], from);
        let parts = face.iter().flat_map(|l| {
            let next = l.iter().cycle().skip(1);
            l.iter().zip(next).map(|(a, b)| cross(at(*a), at(*b)))
        });
        parts.fold([0.0; 3], |s, p| [s[0] + p[0], s[1] + p[1], s[2] + p[2]])
    }

    pub fn volume(&self) -> f64 {
        let from = self.points[0];
        let part = |f: &Face| {
            let corner = minus(self.points[f[0][0] as usize], from);
            dot(corner, self.normal(f))
        };
        (self.faces.iter().map(part).sum::<f64>() / 6.0).abs()
    }

    pub fn heights(&self) -> [f64; 2] {
        let z = || self.points.iter().map(|p| p[2]);
        [
            z().fold(f64::INFINITY, f64::min),
            z().fold(f64::NEG_INFINITY, f64::max),
        ]
    }

    /// Whether any edge is not there once each way.
    fn is_open(&self) -> bool {
        let mut edges: HashMap<(u32, u32), i32> = HashMap::new();
        for l in self.faces.iter().flatten() {
            for (a, b) in l.iter().zip(l.iter().cycle().skip(1)) {
                *edges.entry((*a.min(b), *a.max(b))).or_default() += if a < b { 1 } else { -1 };
            }
        }
        edges.values().any(|n| *n != 0)
    }

    /// What it covers as seen from above, holes included. Something with no
    /// width in plan is as wide as a line.
    pub(crate) fn shadow(&self) -> Vec<Loop> {
        let flat = |l: &Vec<u32>| -> Loop {
            let points = l.iter().map(|i| self.points[*i as usize]);
            points.map(|p| Point2::new(p[0], p[1])).collect()
        };
        let mut all = vec![];
        for face in &self.faces {
            let up = self.normal(face)[2];
            // Those that face down cover what they do the other way round.
            let loops = face.iter().map(flat).map(|mut l| {
                if up < 0.0 {
                    l.reverse();
                }
                l
            });
            if up.abs() > 0.01 {
                all.extend(loops);
            }
        }
        let mut shadow = crate::cut::covered(&all);
        shadow.sort_by(|a, b| {
            let size = |l: &Loop| crate::slab::signed_area(l).abs();
            size(b).total_cmp(&size(a))
        });
        if shadow.is_empty() {
            let of = |i: usize| self.points.iter().map(move |p| p[i]);
            let least = |i| of(i).fold(f64::INFINITY, f64::min) - 1.0;
            let most = |i| of(i).fold(f64::NEG_INFINITY, f64::max) + 1.0;
            let [x, y, to_x, to_y] = [least(0), least(1), most(0), most(1)];
            let corners = [(x, y), (to_x, y), (to_x, to_y), (x, to_y)];
            shadow.push(corners.map(|(x, y)| Point2::new(x, y)).to_vec());
        }
        shadow
    }
}

fn apart(a: Point2, b: Point2) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

/// A line as something with an area, a millimetre wide.
fn strip(a: Point2, b: Point2) -> Option<Loop> {
    let long = apart(a, b);
    let (x, y) = ((b.x - a.x) / long / 2.0, (b.y - a.y) / long / 2.0);
    (long > 0.0).then(|| {
        vec![
            Point2::new(a.x + y, a.y - x),
            Point2::new(b.x + y, b.y - x),
            Point2::new(b.x - y, b.y + x),
            Point2::new(a.x - y, a.y + x),
        ]
    })
}

/// The part of an outline at heights that are not less than nothing.
fn clipped(l: Vec<Corner>, over: impl Fn(f64) -> f64) -> Vec<Corner> {
    let mut kept = vec![];
    for (a, b) in l.iter().zip(l.iter().cycle().skip(1)) {
        let (p, q) = (over(a[2]), over(b[2]));
        if p >= 0.0 {
            kept.push(*a);
        }
        if (p < 0.0) != (q < 0.0) {
            let part = p / (p - q);
            kept.push([0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * part));
        }
    }
    kept
}

/// A mesh where it has been placed, without a copy of it.
#[derive(Debug, Clone)]
pub struct PlacedMesh {
    pub mesh: Arc<Mesh>,
    /// What it covers in plan, before it is placed.
    pub(crate) shadow: Arc<Vec<Loop>>,
    /// Some of it is only a sheet, with nothing behind its faces.
    pub(crate) is_open: bool,
    pub(crate) at: Point2,
    pub(crate) up: f64,
    /// Which way its x runs, with a length of one.
    pub(crate) along: (f64, f64),
    /// Its x is turned over before anything else.
    pub(crate) mirrored: bool,
}

impl PartialEq for PlacedMesh {
    fn eq(&self, other: &Self) -> bool {
        let place = |m: &Self| (m.at, m.up, m.along, m.mirrored);
        place(self) == place(other)
            && (Arc::ptr_eq(&self.mesh, &other.mesh) || self.mesh == other.mesh)
    }
}

impl PlacedMesh {
    pub(crate) fn new(mesh: Arc<Mesh>) -> Self {
        Self {
            shadow: Arc::new(mesh.shadow()),
            is_open: mesh.is_open(),
            mesh,
            at: Point2::new(0.0, 0.0),
            up: 0.0,
            along: (1.0, 0.0),
            mirrored: false,
        }
    }

    fn place(&self, p: Point2) -> Point2 {
        let x = if self.mirrored { -p.x } else { p.x };
        let (cos, sin) = self.along;
        Point2::new(
            self.at.x + x * cos - p.y * sin,
            self.at.y + x * sin + p.y * cos,
        )
    }

    /// Moves it again, from where it is now.
    pub(crate) fn placed(&self, at: Point2, up: f64, along: (f64, f64), mirrored: bool) -> Self {
        let by = Self {
            at,
            along,
            mirrored,
            ..self.clone()
        };
        // Turning it over swaps which way it had been turned.
        let own = (
            self.along.0,
            if mirrored {
                -self.along.1
            } else {
                self.along.1
            },
        );
        Self {
            at: by.place(self.at),
            up: self.up + up,
            along: (
                own.0 * along.0 - own.1 * along.1,
                own.0 * along.1 + own.1 * along.0,
            ),
            mirrored: self.mirrored != mirrored,
            ..self.clone()
        }
    }

    /// Whether its faces run clockwise as seen from outside.
    pub fn is_flipped(&self) -> bool {
        self.mirrored
    }

    pub fn points(&self) -> impl Iterator<Item = Corner> + '_ {
        self.mesh.points.iter().map(|p| {
            let q = self.place(Point2::new(p[0], p[1]));
            [q.x, q.y, p[2] + self.up]
        })
    }

    /// What it covers as seen from above, holes included.
    pub fn from_above(&self) -> Vec<Loop> {
        let place = |l: &Loop| l.iter().map(|p| self.place(*p)).collect();
        self.shadow.iter().map(place).collect()
    }

    /// One outline that holds what it covers, which is what it covers if that
    /// is all in one.
    pub(crate) fn outline(&self) -> Loop {
        let mut parts = self.shadow.iter().filter(|l| signed_area(l) > 0.0);
        match (parts.next(), parts.next()) {
            (Some(only), None) => only.clone(),
            _ => crate::stair::hull(self.shadow.iter().flatten().copied().collect()),
        }
    }

    /// What it covers of a plan between two elevations, holes included.
    pub(crate) fn between(&self, low: f64, high: f64) -> Vec<Loop> {
        // Where it was made, so that every face still has the same side up.
        let home = Self {
            at: Point2::new(0.0, 0.0),
            up: 0.0,
            along: (1.0, 0.0),
            mirrored: false,
            ..self.clone()
        };
        let ends = [low - self.up, high - self.up];
        let caps = ends.map(|z| crate::cut::pieces(&home.level_with(z), &[], false));
        let mut all = caps.concat();
        for face in &self.mesh.faces {
            let up = self.mesh.normal(face)[2];
            if up == 0.0 && !self.is_open {
                continue;
            }
            for l in face {
                let corners = l.iter().map(|i| self.mesh.points[*i as usize]).collect();
                let over = clipped(corners, |z| z - ends[0]);
                let within = clipped(over, |z| ends[1] - z);
                let mut flat: Loop = within.iter().map(|p| Point2::new(p[0], p[1])).collect();
                if up < 0.0 {
                    flat.reverse();
                }
                if flat.len() < 3 {
                    continue;
                }
                // An upright sheet covers no more than a line.
                if self.is_open {
                    let far = |from: Point2| {
                        let by = |a: &&Point2, b: &&Point2| {
                            apart(from, **a).total_cmp(&apart(from, **b))
                        };
                        flat.iter().max_by(by).copied().unwrap_or(from)
                    };
                    let a = far(flat[0]);
                    let b = far(a);
                    if signed_area(&flat).abs() < apart(a, b) {
                        all.extend(strip(a, b));
                    }
                }
                all.push(flat);
            }
        }
        let place = |l: Loop| l.into_iter().map(|p| self.place(p)).collect();
        crate::cut::covered(&all).into_iter().map(place).collect()
    }

    /// Its outlines where it is level with an elevation, holes included.
    pub fn level_with(&self, elevation: f64) -> Vec<Loop> {
        self.sliced(|p| p[2] - elevation, |p| Point2::new(p[0], p[1]))
    }

    /// Its outlines on a plane, given how far a point is from that and where
    /// it is on it. A sheet is as wide as a line there.
    pub(crate) fn sliced(
        &self,
        beyond: impl Fn(Corner) -> f64,
        on: impl Fn(Corner) -> Point2,
    ) -> Vec<Loop> {
        let points: Vec<_> = self.points().collect();
        let beyond: Vec<_> = points.iter().map(|p| beyond(*p)).collect();
        let is_past = |i: u32| beyond[i as usize] > 0.0;
        // Where each edge meets the plane, by its two corners, which the face
        // on its other side has too.
        type Edge = (u32, u32);
        let mut next: BTreeMap<Edge, Vec<Edge>> = BTreeMap::new();
        let mut at: HashMap<Edge, Point2> = HashMap::new();
        for face in &self.mesh.faces {
            let mut met: Vec<(Edge, Point2)> = vec![];
            for l in face {
                for (a, b) in l.iter().zip(l.iter().cycle().skip(1)) {
                    if is_past(*a) == is_past(*b) {
                        continue;
                    }
                    let edge = (*a.min(b), *a.max(b));
                    let [i, j] = [edge.0 as usize, edge.1 as usize];
                    let part = beyond[i] / (beyond[i] - beyond[j]);
                    let [p, q] = [points[i], points[j]];
                    let middle = [0, 1, 2].map(|k| p[k] + (q[k] - p[k]) * part);
                    met.push((edge, on(middle)));
                }
            }
            let Some((_, first)) = met.first().copied() else {
                continue;
            };
            // They are all in a line, in and out of the face by turns.
            let reach = |of: fn(&Point2) -> f64| {
                let far = met.iter().map(|(_, p)| (of(p) - of(&first)).abs());
                far.fold(0.0, f64::max)
            };
            match reach(|p| p.x) > reach(|p| p.y) {
                true => met.sort_by(|a, b| a.1.x.total_cmp(&b.1.x)),
                false => met.sort_by(|a, b| a.1.y.total_cmp(&b.1.y)),
            }
            for &[(a, p), (b, q)] in met.as_chunks::<2>().0 {
                next.entry(a).or_default().push(b);
                next.entry(b).or_default().push(a);
                at.insert(a, p);
                at.insert(b, q);
            }
        }
        let mut loops = vec![];
        // From one end to the other of what is not closed, and then the rest.
        let ends = next.iter().filter(|(_, to)| to.len() == 1);
        let mut ends: Vec<Edge> = ends.map(|(edge, _)| *edge).collect();
        while let Some(start) = ends.pop().or_else(|| next.keys().next().copied()) {
            if !next.contains_key(&start) {
                continue;
            }
            let mut outline: Loop = vec![];
            let mut edge = start;
            while let Some(to) = next.get_mut(&edge).and_then(Vec::pop) {
                outline.push(at[&edge]);
                if let Some(back) = next.get_mut(&to)
                    && let Some(i) = back.iter().position(|e| *e == edge)
                {
                    back.swap_remove(i);
                }
                if next[&edge].is_empty() {
                    next.remove(&edge);
                }
                edge = to;
            }
            if next.get(&edge).is_some_and(Vec::is_empty) {
                next.remove(&edge);
            }
            if edge != start {
                outline.push(at[&edge]);
            }
            // A crack is closed, but there is nothing inside a sheet.
            if edge != start && apart(at[&start], at[&edge]) > 1.0 {
                loops.extend(outline.windows(2).filter_map(|w| strip(w[0], w[1])));
                continue;
            }
            let near = |a: &Point2, b: &Point2| apart(*a, *b) < 1e-6;
            outline.dedup_by(|a, b| near(a, b));
            while outline.len() > 1 && near(&outline[0], &outline[outline.len() - 1]) {
                outline.pop();
            }
            if outline.len() >= 3 {
                loops.push(outline);
            }
        }
        loops
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A square tube on its side along y, 100 wide with a hole of 60, and 1000 long.
    fn tube() -> PlacedMesh {
        let ring = |half: f64, y: f64| {
            let at = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
            at.map(|(x, z)| [x * half, y, z * half + 50.0])
        };
        let points = [
            ring(50.0, 0.0),
            ring(30.0, 0.0),
            ring(50.0, 1000.0),
            ring(30.0, 1000.0),
        ];
        let mut faces: Vec<Face> = vec![
            vec![vec![0, 1, 2, 3], vec![7, 6, 5, 4]],
            vec![vec![11, 10, 9, 8], vec![12, 13, 14, 15]],
        ];
        for i in 0..4 {
            let j = (i + 1) % 4;
            faces.push(vec![vec![j, i, 8 + i, 8 + j]]);
            faces.push(vec![vec![4 + i, 4 + j, 12 + j, 12 + i]]);
        }
        PlacedMesh::new(Arc::new(Mesh::new(points.concat(), faces).unwrap()))
    }

    fn size(loops: &[Loop]) -> Vec<f64> {
        let mut all: Vec<_> = loops.iter().map(|l| signed_area(l).abs().round()).collect();
        all.sort_by(f64::total_cmp);
        all
    }

    #[test]
    fn a_tube_is_cut_with_its_hole() {
        let tube = tube();
        assert!((tube.mesh.volume() - 6.4e6).abs() < 1.0);
        assert_eq!(size(&tube.from_above()), [1e5]);
        let across = tube.sliced(|p| p[1] - 500.0, |p| Point2::new(p[0], p[2]));
        assert_eq!(size(&across), [3600.0, 10000.0]);
        // Level with its middle it is two strips, and with its bottom one.
        assert_eq!(size(&tube.level_with(50.0)), [2e4, 2e4]);
        assert_eq!(size(&tube.level_with(10.0)), [1e5]);
        assert!(tube.level_with(101.0).is_empty());
    }

    #[test]
    fn all_of_it_between_two_heights_counts() {
        // A bar 100 thick that falls 1000 in its length of 10000.
        let end = |x: f64, z: f64| {
            let at = [(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)];
            at.map(|(y, up)| [x, y, z + up])
        };
        let points = [end(0.0, 1000.0), end(10_000.0, 0.0)].concat();
        let mut faces: Vec<Face> = vec![vec![vec![3, 2, 1, 0]], vec![vec![4, 5, 6, 7]]];
        for i in 0..4 {
            let j = (i + 1) % 4;
            faces.push(vec![vec![i, j, 4 + j, 4 + i]]);
        }
        let mesh = PlacedMesh::new(Arc::new(Mesh::new(points, faces).unwrap()));
        assert_eq!(size(&mesh.between(0.0, 1100.0)), [1e6]);
        // It is in this band for 2000 along, and level with its middle for 1000.
        assert_eq!(size(&mesh.between(500.0, 600.0)), [2e5]);
        assert_eq!(size(&mesh.level_with(550.0)), [1e5]);
        let turned = mesh.placed(Point2::new(5.0, 6.0), 40.0, (0.6, 0.8), true);
        assert_eq!(size(&turned.between(540.0, 640.0)), [2e5]);
        assert!(mesh.between(2000.0, 2100.0).is_empty());
        // Holes stay.
        assert_eq!(size(&tube().between(30.0, 70.0)), [2e4, 2e4]);
    }

    #[test]
    fn sheets_are_as_wide_as_a_line() {
        // Two upright ones, joined at a right angle.
        let plan = [(0.0, 0.0), (1000.0, 0.0), (1000.0, 1000.0)];
        let points = [0.0, 1000.0].map(|z| plan.map(|(x, y)| [x, y, z]));
        let faces = vec![vec![vec![0, 1, 4, 3]], vec![vec![1, 2, 5, 4]]];
        let sheets = PlacedMesh::new(Arc::new(Mesh::new(points.concat(), faces).unwrap()));
        let all = |loops: Vec<Loop>| size(&loops).iter().sum::<f64>();
        // Cut through, all of it within, and level with it.
        for area in [
            all(sheets.between(0.0, 500.0)),
            all(sheets.between(-100.0, 1100.0)),
            all(sheets.level_with(500.0)),
        ] {
            assert!((area - 2000.0).abs() < 2.0, "{area}");
        }
        assert!(sheets.between(1100.0, 1200.0).is_empty());
        assert!(!tube().is_open);
    }

    #[test]
    fn placing_twice_is_the_same_as_each_in_turn() {
        let (sin, cos) = 0.7f64.sin_cos();
        for (first, second) in [(false, false), (true, false), (false, true), (true, true)] {
            let once = tube().placed(Point2::new(300.0, 40.0), 5.0, (cos, sin), first);
            let twice = once.placed(Point2::new(-20.0, 7.0), 3.0, (sin, cos), second);
            assert_eq!(twice.is_flipped(), first != second);
            let by = PlacedMesh {
                at: Point2::new(-20.0, 7.0),
                along: (sin, cos),
                mirrored: second,
                ..tube()
            };
            for (p, q) in once.points().zip(twice.points()) {
                let there = by.place(Point2::new(p[0], p[1]));
                let far = (there.x - q[0]).hypot(there.y - q[1]) + (p[2] + 3.0 - q[2]).abs();
                assert!(far < 1e-6, "{first} {second}");
            }
        }
    }

    #[test]
    fn meshes_with_faces_missing_are_refused() {
        assert!(Mesh::new(vec![[0.0; 3]; 3], vec![vec![vec![0, 1, 3]]]).is_err());
        assert!(Mesh::new(vec![[f64::NAN; 3]; 3], vec![vec![vec![0, 1, 2]]]).is_err());
        assert!(serde_json::from_str::<Mesh>(r#"{"points":[],"faces":[]}"#).is_err());
    }
}
