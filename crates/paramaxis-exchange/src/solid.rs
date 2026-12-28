//! The shapes of things in an IFC file, whatever way they are described, as
//! upright solids where they are and meshes where they are not.

use std::collections::HashMap;
use std::f64::consts::{PI, TAU};

use paramaxis_core::{Color, Line2, Loop, Point2};

use crate::step::{Entities, Value};

pub type Vec3 = [f64; 3];

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn minus(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn unit(a: Vec3) -> Option<Vec3> {
    let length = dot(a, a).sqrt();
    (length > 1e-12).then(|| a.map(|v| v / length))
}

/// A position and the directions of its axes, which may also scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub axes: [Vec3; 3],
    pub origin: Vec3,
}

impl Frame {
    pub const WORLD: Self = Self {
        axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        origin: [0.0; 3],
    };

    pub fn turn(&self, v: Vec3) -> Vec3 {
        let [x, y, z] = self.axes;
        [0, 1, 2].map(|i| x[i] * v[0] + y[i] * v[1] + z[i] * v[2])
    }

    pub fn apply(&self, p: Vec3) -> Vec3 {
        let turned = self.turn(p);
        [0, 1, 2].map(|i| turned[i] + self.origin[i])
    }

    /// This frame with another placed within it.
    pub fn then(&self, inner: &Self) -> Self {
        Self {
            axes: inner.axes.map(|a| self.turn(a)),
            origin: self.apply(inner.origin),
        }
    }

    /// Whether z still points straight up, and lengths are unchanged.
    pub fn is_upright(&self) -> bool {
        let [x, y, z] = self.axes;
        let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
        near(z[2], 1.0) && near(dot(x, x), 1.0) && near(cross(x, y)[2], 1.0)
    }

    pub fn angle(&self) -> f64 {
        self.axes[0][1].atan2(self.axes[0][0])
    }
}

#[derive(Debug, Clone)]
pub enum Shape {
    Upright {
        /// Anticlockwise.
        outline: Loop,
        holes: Vec<Loop>,
        low: f64,
        high: f64,
    },
    Mesh(Mesh),
}

#[derive(Debug, Clone)]
pub struct Part {
    pub shape: Shape,
    pub color: Option<Color>,
    /// Something was cut off that is not shown.
    pub clipped: bool,
}

impl Part {
    pub fn points(&self) -> Vec<Point2> {
        match &self.shape {
            Shape::Upright { outline, .. } => outline.clone(),
            Shape::Mesh(mesh) => mesh
                .points
                .iter()
                .map(|p| Point2::new(p[0], p[1]))
                .collect(),
        }
    }

    pub fn volume(&self) -> f64 {
        match &self.shape {
            Shape::Upright {
                outline,
                holes,
                low,
                high,
            } => {
                let cut: f64 = holes.iter().map(|l| area(l).abs()).sum();
                (area(outline).abs() - cut) * (high - low)
            }
            Shape::Mesh(mesh) => mesh.volume(),
        }
    }

    pub fn heights(&self) -> [f64; 2] {
        match &self.shape {
            Shape::Upright { low, high, .. } => [*low, *high],
            Shape::Mesh(mesh) => mesh.heights(),
        }
    }
}

/// Corners, and faces that each have an outline and perhaps holes.
#[derive(Debug, Clone, Default)]
pub struct Mesh {
    pub points: Vec<Vec3>,
    pub faces: Vec<Vec<Vec<usize>>>,
}

impl Mesh {
    /// Joins up corners that are in the same place, and makes faces face outwards.
    fn new(points: &[Vec3], faces: Vec<Vec<Vec<usize>>>) -> Option<Self> {
        let mut mesh = Self::default();
        let mut seen: HashMap<[i64; 3], usize> = HashMap::new();
        let welded: Vec<usize> = points
            .iter()
            .map(|p| {
                let key = p.map(|v| (v * 10.0).round() as i64);
                // Either side of a rounding boundary is still the same place.
                let mut around = (0..27).map(|n| {
                    let step = [n % 3, n / 3 % 3, n / 9].map(|s| [0, -1, 1][s as usize]);
                    [key[0] + step[0], key[1] + step[1], key[2] + step[2]]
                });
                if let Some(i) = around.find_map(|k| seen.get(&k)) {
                    return *i;
                }
                mesh.points.push(*p);
                seen.insert(key, mesh.points.len() - 1);
                mesh.points.len() - 1
            })
            .collect();
        for face in faces {
            let loops: Vec<Vec<usize>> = face
                .into_iter()
                .filter_map(|l| {
                    let corners: Option<Vec<_>> =
                        l.into_iter().map(|i| welded.get(i).copied()).collect();
                    let mut corners = corners?;
                    corners.dedup();
                    if corners.len() > 1 && corners.first() == corners.last() {
                        corners.pop();
                    }
                    (corners.len() >= 3).then_some(corners)
                })
                .collect();
            if !loops.is_empty() {
                mesh.faces.push(loops);
            }
        }
        mesh.points.first()?;
        if mesh.volume() < 0.0 {
            mesh.faces.iter_mut().flatten().for_each(|l| l.reverse());
        }
        (!mesh.faces.is_empty()).then_some(mesh)
    }

    pub fn heights(&self) -> [f64; 2] {
        let z = || self.points.iter().map(|p| p[2]);
        [z().fold(f64::MAX, f64::min), z().fold(f64::MIN, f64::max)]
    }

    /// The area of its level faces at a height, and whether a slope goes up to there.
    pub fn top(&self, high: f64) -> (f64, bool) {
        let (mut level, mut sloping, mut steep) = (0.0, false, false);
        for face in &self.faces {
            let up = self.normal(face).map_or(0.0, |n| n[2]);
            let corners = || face.iter().flatten().map(|i| self.points[*i]);
            // No roof is steeper than this.
            if up < 0.17 || !corners().any(|p| high - p[2] < 1.0) {
                continue;
            }
            if up < 0.99999 {
                sloping |= up >= 0.3;
                steep = true;
                continue;
            }
            let flat = |l: &Vec<usize>| -> Loop {
                let points = l.iter().map(|i| self.points[*i]);
                points.map(|p| Point2::new(p[0], p[1])).collect()
            };
            // Holes run the other way round.
            level += face.iter().map(|l| area(&flat(l))).sum::<f64>();
        }
        // Under a level top, a steep face is the side of a wall that leans.
        (level, sloping || (steep && level == 0.0))
    }

    fn volume(&self) -> f64 {
        let from = self.points[0];
        let corner = |i: usize| minus(self.points[i], from);
        let fan = |l: &Vec<usize>| -> f64 {
            let parts =
                (1..l.len() - 1).map(|i| dot(corner(l[0]), cross(corner(l[i]), corner(l[i + 1]))));
            parts.sum()
        };
        self.faces.iter().flatten().map(fan).sum::<f64>() / 6.0
    }

    /// Which way a face faces, with a length of one.
    fn normal(&self, face: &[Vec<usize>]) -> Option<Vec3> {
        let outer = face.first()?;
        let from = self.points[outer[0]];
        let mut total = [0.0; 3];
        for i in 1..outer.len() - 1 {
            let [a, b] = [i, i + 1].map(|i| minus(self.points[outer[i]], from));
            let part = cross(a, b);
            total = [0, 1, 2].map(|i| total[i] + part[i]);
        }
        unit(total)
    }

    /// The edges all round the faces on top, joined into loops. Each corner
    /// has the direction that the face after it faces in. `None` if the faces
    /// do not fit together.
    pub fn top_rim(&self) -> Option<Vec<Vec<(Vec3, Vec3)>>> {
        let mut after: HashMap<(usize, usize), Vec3> = HashMap::new();
        for face in &self.faces {
            let Some(normal) = self.normal(face).filter(|n| n[2] > 0.01) else {
                continue;
            };
            for l in face {
                for i in 0..l.len() {
                    let edge = (l[i], l[(i + 1) % l.len()]);
                    if after.remove(&(edge.1, edge.0)).is_none()
                        && after.insert(edge, normal).is_some()
                    {
                        return None;
                    }
                }
            }
        }
        let mut next: HashMap<usize, (usize, Vec3)> = HashMap::new();
        for ((from, to), normal) in after {
            if next.insert(from, (to, normal)).is_some() {
                return None;
            }
        }
        let mut loops = vec![];
        while let Some(start) = next.keys().min().copied() {
            let mut rim = vec![];
            let mut at = start;
            loop {
                let (to, normal) = next.remove(&at)?;
                rim.push((self.points[at], normal));
                at = to;
                if at == start {
                    break;
                }
            }
            loops.push(rim);
        }
        Some(loops)
    }

    /// The same thing as upright solids, if it is level above and below with
    /// nothing in between.
    fn upright(&self) -> Option<Vec<Shape>> {
        let [low, high] = self.heights();
        let level = |p: &Vec3| p[2] - low < 0.5 || high - p[2] < 0.5;
        if high - low < 1.0 || !self.points.iter().all(level) {
            return None;
        }
        let rim = self.top_rim()?;
        let on_top = rim.iter().flatten().all(|(p, _)| high - p[2] < 0.5);
        let loops = rim.iter().map(|l| {
            let points = l.iter().map(|(p, _)| Point2::new(p[0], p[1]));
            tidy(points.collect())
        });
        let loops: Vec<_> = loops.collect::<Option<_>>()?;
        (on_top && !loops.is_empty()).then(|| solids(loops, low, high))
    }

    /// The outline that just holds everything, as seen from above.
    pub fn hull(&self) -> Option<Loop> {
        let points = self.points.iter().map(|p| Point2::new(p[0], p[1]));
        hull(points.collect())
    }
}

pub fn hull(mut points: Vec<Point2>) -> Option<Loop> {
    points.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let half = |points: &mut dyn Iterator<Item = &Point2>| {
        let mut line: Loop = vec![];
        for p in points {
            while let [.., a, b] = line[..] {
                if (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x) > 0.0 {
                    break;
                }
                line.pop();
            }
            line.push(*p);
        }
        line.pop();
        line
    };
    let mut outline = half(&mut points.iter());
    outline.extend(half(&mut points.iter().rev()));
    tidy(outline)
}

/// Sorts loops into outlines and the holes in them.
fn solids(loops: Vec<Loop>, low: f64, high: f64) -> Vec<Shape> {
    let (mut outer, holes): (Vec<_>, Vec<_>) = loops.into_iter().partition(|l| area(l) > 0.0);
    if outer.is_empty() {
        outer = holes
            .iter()
            .map(|l| l.iter().rev().copied().collect())
            .collect();
        return outer
            .into_iter()
            .map(|outline| Shape::Upright {
                outline,
                holes: vec![],
                low,
                high,
            })
            .collect();
    }
    let only = outer.len() == 1;
    let shape = |outline: Loop| Shape::Upright {
        holes: holes
            .iter()
            .filter(|h| only || inside(&outline, h[0]))
            .cloned()
            .collect(),
        outline,
        low,
        high,
    };
    outer.into_iter().map(shape).collect()
}

pub fn area(points: &[Point2]) -> f64 {
    let o = points[0];
    let next = points.iter().cycle().skip(1);
    let twice = points
        .iter()
        .zip(next)
        .map(|(a, b)| (a.x - o.x) * (b.y - o.y) - (b.x - o.x) * (a.y - o.y));
    twice.sum::<f64>() / 2.0
}

pub fn inside(points: &[Point2], p: Point2) -> bool {
    let next = points.iter().cycle().skip(1);
    let crossed = points.iter().zip(next).filter(|(a, b)| {
        (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y)
    });
    crossed.count() % 2 == 1
}

/// Removes corners that are on top of each other or in the middle of a
/// straight edge. `None` if too little is left.
pub fn tidy(mut points: Loop) -> Option<Loop> {
    let mut i = 0;
    while points.len() >= 3 && i < points.len() {
        let count = points.len();
        let (a, b, c) = (
            points[(i + count - 1) % count],
            points[i],
            points[(i + 1) % count],
        );
        let (along, over) = (Line2::new(a, c), Line2::new(a, b));
        let close = over.length() < 1.0;
        let straight = along.length() > 1.0
            && along.left_of(b).abs() < 0.05
            && (0.0..=along.length()).contains(&along.distance_along(b));
        if close || straight {
            points.remove(i);
            // The one before may be in the way now.
            i = i.saturating_sub(1);
        } else {
            i += 1;
        }
    }
    (points.len() >= 3 && area(&points).abs() >= 1.0).then_some(points)
}

/// How deeply shapes may be built out of one another.
const MAX_DEPTH: usize = 24;

/// Reads shapes out of a file, giving them in millimetres.
pub struct Shapes<'a> {
    entities: &'a Entities,
    /// Millimetres in a unit of length, and radians in one of angle.
    pub scale: f64,
    pub turn: f64,
    /// The colour of each item that has one.
    colors: HashMap<u64, Color>,
}

impl<'a> Shapes<'a> {
    pub fn new(entities: &'a Entities, scale: f64, turn: f64) -> Self {
        let mut shapes = Self {
            entities,
            scale,
            turn,
            colors: HashMap::new(),
        };
        for entity in entities.values().filter(|e| e.kind == "IFCSTYLEDITEM") {
            let item = entity.value(0).reference();
            let color = entity
                .value(1)
                .references()
                .find_map(|s| shapes.color(s, 0));
            if let (Some(item), Some(color)) = (item, color) {
                shapes.colors.insert(item, color);
            }
        }
        shapes
    }

    fn color(&self, id: u64, depth: usize) -> Option<Color> {
        let entity = self.entities.get(&id).filter(|_| depth < 5)?;
        match entity.kind.as_str() {
            "IFCCOLOURRGB" => {
                let part = |i| entity.value(i).number().map(|v| (v * 255.0).round() as u8);
                Some(Color {
                    r: part(1)?,
                    g: part(2)?,
                    b: part(3)?,
                })
            }
            "IFCSURFACESTYLE"
            | "IFCPRESENTATIONSTYLEASSIGNMENT"
            | "IFCSURFACESTYLESHADING"
            | "IFCSURFACESTYLERENDERING" => {
                let values = entity.values.iter();
                let inner = values.flat_map(|v| v.references().chain(v.reference()));
                inner
                    .collect::<Vec<_>>()
                    .into_iter()
                    .find_map(|i| self.color(i, depth + 1))
            }
            _ => None,
        }
    }

    fn value(&self, id: u64, i: usize) -> &'a Value {
        const MISSING: &Value = &Value::Missing;
        self.entities.get(&id).map_or(MISSING, |e| e.value(i))
    }

    fn kind(&self, id: u64) -> &'a str {
        self.entities.get(&id).map_or("", |e| &e.kind)
    }

    fn length(&self, id: u64, i: usize) -> Option<f64> {
        self.value(id, i).number().map(|v| v * self.scale)
    }

    fn numbers(&self, value: &Value) -> Vec<f64> {
        value.list().iter().filter_map(Value::number).collect()
    }

    /// A point, with a height of nothing if it has none.
    fn point(&self, value: &Value) -> Vec3 {
        let at = value.reference().map(|id| self.value(id, 0));
        let v = self.numbers(at.unwrap_or(value));
        [0, 1, 2].map(|i| v.get(i).copied().unwrap_or(0.0) * self.scale)
    }

    fn direction(&self, value: &Value) -> Option<Vec3> {
        let v = self.numbers(self.value(value.reference()?, 0));
        unit([0, 1, 2].map(|i| v.get(i).copied().unwrap_or(0.0)))
    }

    pub fn axes(&self, id: Option<u64>) -> Frame {
        let Some(id) = id else {
            return Frame::WORLD;
        };
        let origin = self.point(self.value(id, 0));
        let (z, x) = match self.kind(id) {
            "IFCAXIS2PLACEMENT2D" => (None, self.direction(self.value(id, 1))),
            _ => (
                self.direction(self.value(id, 1)),
                self.direction(self.value(id, 2)),
            ),
        };
        let z = z.unwrap_or([0.0, 0.0, 1.0]);
        let x = x.unwrap_or([1.0, 0.0, 0.0]);
        // What is left of x once square to z.
        let along = dot(x, z);
        let square = unit([0, 1, 2].map(|i| x[i] - z[i] * along));
        let x = square.unwrap_or_else(|| {
            let other = if z[0].abs() < 0.9 {
                [1.0, 0.0, 0.0]
            } else {
                [0.0, 1.0, 0.0]
            };
            unit(cross(other, z)).unwrap_or([1.0, 0.0, 0.0])
        });
        Frame {
            axes: [x, cross(z, x), z],
            origin,
        }
    }

    pub fn placement(&self, id: Option<u64>) -> Frame {
        let mut frame = Frame::WORLD;
        let mut at = id;
        // Nothing is placed this deep, unless in a circle.
        for _ in 0..64 {
            let Some(id) = at.filter(|id| self.kind(*id) == "IFCLOCALPLACEMENT") else {
                break;
            };
            frame = self.axes(self.value(id, 1).reference()).then(&frame);
            at = self.value(id, 0).reference();
        }
        frame
    }

    /// The items of a product's shape that go by a name, such as `Body`.
    fn representation(&self, product: u64, name: &str) -> Vec<u64> {
        let Some(shape) = self.value(product, 6).reference() else {
            return vec![];
        };
        let mut representations = self.value(shape, 2).references();
        let named = representations.find(|r| {
            self.value(*r, 1)
                .text()
                .is_some_and(|n| n.eq_ignore_ascii_case(name))
        });
        named.map_or(vec![], |r| self.value(r, 3).references().collect())
    }

    /// Everything solid that a product is made of.
    pub fn parts(&self, product: u64, frame: &Frame) -> Vec<Part> {
        let mut parts = vec![];
        let body = ["Body", "Facetation"].map(|n| self.representation(product, n));
        for item in body.into_iter().find(|b| !b.is_empty()).unwrap_or_default() {
            self.item(item, frame, None, &mut parts, 0);
        }
        parts
    }

    /// The line a wall was drawn along, if it is straight or a single arc.
    pub fn axis(&self, product: u64, frame: &Frame) -> Option<Line2> {
        let items = self.representation(product, "Axis");
        let curve = items.first().filter(|_| items.len() == 1)?;
        self.plan_line(*curve, frame)
    }

    /// The lines and arcs that a curve is made of, each as long as can be.
    pub fn plan_lines(&self, curve: u64, frame: &Frame) -> Vec<Line2> {
        let points = self.plan_points(curve, frame).unwrap_or_default();
        let (mut from, mut parts) = (0, vec![]);
        while from + 1 < points.len() {
            let fits = |to: &usize| {
                let on = &points[from..=*to];
                // A few corners can be on a circle without being an arc.
                let line = one_line(on).filter(|l| on.len() >= 5 || !l.is_arc());
                line.map(|line| (*to, line))
            };
            let longest = (from + 1..points.len()).rev().find_map(|to| fits(&to));
            let Some((to, line)) = longest else {
                // Too short to be anything.
                from += 1;
                continue;
            };
            parts.push(line);
            from = to;
        }
        parts
    }

    fn plan_points(&self, curve: u64, frame: &Frame) -> Option<Vec<Point2>> {
        let points = self.curve(curve, 0)?.into_iter().map(|p| {
            let [x, y, _] = frame.apply([p.x, p.y, 0.0]);
            Point2::new(x, y)
        });
        Some(points.collect())
    }

    pub fn plan_line(&self, curve: u64, frame: &Frame) -> Option<Line2> {
        one_line(&self.plan_points(curve, frame)?)
    }

    fn item(
        &self,
        id: u64,
        frame: &Frame,
        color: Option<Color>,
        out: &mut Vec<Part>,
        depth: usize,
    ) {
        if depth > MAX_DEPTH {
            return;
        }
        let color = self.colors.get(&id).copied().or(color);
        let mut add = |shape| {
            out.push(Part {
                shape,
                color,
                clipped: false,
            });
        };
        let mesh = |points: Vec<Vec3>, faces| {
            let points: Vec<_> = points.into_iter().map(|p| frame.apply(p)).collect();
            let mesh = Mesh::new(&points, faces);
            mesh.map_or(vec![], |m| {
                m.upright().unwrap_or_else(|| vec![Shape::Mesh(m)])
            })
        };
        let within = |i| frame.then(&self.axes(self.value(id, i).reference()));
        match self.kind(id) {
            "IFCEXTRUDEDAREASOLID" | "IFCEXTRUDEDAREASOLIDTAPERED" => {
                let frame = within(1);
                let (Some(profile), Some(along), Some(length)) = (
                    self.value(id, 0).reference(),
                    self.direction(self.value(id, 2)),
                    self.length(id, 3),
                ) else {
                    return;
                };
                for (outline, holes) in self.profile(profile, 0) {
                    extrude(&frame, outline, holes, along.map(|v| v * length))
                        .into_iter()
                        .for_each(&mut add);
                }
            }
            "IFCMAPPEDITEM" => {
                let Some(source) = self.value(id, 0).reference() else {
                    return;
                };
                let target = self.value(id, 1).reference();
                let target = target.map_or(Frame::WORLD, |t| self.operator(t));
                let origin = self.axes(self.value(source, 0).reference());
                // Where the source's own origin goes, the target does.
                let frame = frame.then(&target).then(&invert(&origin));
                let Some(representation) = self.value(source, 1).reference() else {
                    return;
                };
                for item in self.value(representation, 3).references() {
                    self.item(item, &frame, color, out, depth + 1);
                }
            }
            "IFCBOOLEANCLIPPINGRESULT" | "IFCBOOLEANRESULT" => {
                let before = out.len();
                let word = self.value(id, 0);
                let both = *word == Value::Word("UNION".into());
                for i in if both { 1..3 } else { 1..2 } {
                    if let Some(operand) = self.value(id, i).reference() {
                        self.item(operand, frame, color, out, depth + 1);
                    }
                }
                out[before..].iter_mut().for_each(|p| p.clipped |= !both);
            }
            "IFCCSGSOLID" => {
                if let Some(root) = self.value(id, 0).reference() {
                    self.item(root, frame, color, out, depth + 1);
                }
            }
            "IFCBLOCK" => {
                let sizes = [1, 2, 3].map(|i| self.length(id, i));
                let [Some(x), Some(y), Some(z)] = sizes else {
                    return;
                };
                extrude(&within(0), rectangle(0.0, 0.0, x, y), vec![], [0.0, 0.0, z])
                    .into_iter()
                    .for_each(add);
            }
            "IFCFACETEDBREP" | "IFCFACETEDBREPWITHVOIDS" | "IFCADVANCEDBREP" => {
                let shell = self.value(id, 0).reference();
                let (points, faces) = self.shells(shell.into_iter().collect());
                mesh(points, faces).into_iter().for_each(add);
            }
            "IFCSHELLBASEDSURFACEMODEL" | "IFCFACEBASEDSURFACEMODEL" => {
                for shell in self.value(id, 0).references() {
                    let (points, faces) = self.shells(vec![shell]);
                    mesh(points, faces).into_iter().for_each(&mut add);
                }
            }
            "IFCPOLYGONALFACESET" => {
                let faces = self.value(id, 2).references().map(|face| {
                    let index = |v: &Value| v.list().iter().filter_map(index).collect::<Vec<_>>();
                    let holes = self.value(face, 1).list().iter().map(index);
                    let outer = index(self.value(face, 0));
                    std::iter::once(outer).chain(holes).collect()
                });
                mesh(self.point_list(id), faces.collect())
                    .into_iter()
                    .for_each(add);
            }
            "IFCTRIANGULATEDFACESET" => {
                let triangles = self.value(id, 3).list().iter();
                let faces = triangles.map(|t| vec![t.list().iter().filter_map(index).collect()]);
                mesh(self.point_list(id), faces.collect())
                    .into_iter()
                    .for_each(add);
            }
            _ => {}
        }
    }

    fn point_list(&self, id: u64) -> Vec<Vec3> {
        let list = self.value(id, 0).reference().map(|l| self.value(l, 0));
        let list = list.map_or(&[][..], Value::list);
        list.iter().map(|p| self.point(p)).collect()
    }

    /// The faces of shells, ignoring any that are not made of straight edges.
    fn shells(&self, shells: Vec<u64>) -> (Vec<Vec3>, Vec<Vec<Vec<usize>>>) {
        let (mut points, mut faces) = (vec![], vec![]);
        for shell in shells {
            for face in self.value(shell, 0).references() {
                let mut loops: Vec<(bool, Vec<usize>)> = vec![];
                for bound in self.value(face, 0).references() {
                    let Some(round) = self.value(bound, 0).reference() else {
                        continue;
                    };
                    let from = points.len();
                    points.extend(self.corners(round));
                    let mut corners: Vec<_> = (from..points.len()).collect();
                    if *self.value(bound, 1) == Value::Word("F".into()) {
                        corners.reverse();
                    }
                    loops.push((self.kind(bound) == "IFCFACEOUTERBOUND", corners));
                }
                loops.sort_by_key(|(outer, _)| !outer);
                faces.push(loops.into_iter().map(|(_, l)| l).collect());
            }
        }
        (points, faces)
    }

    fn corners(&self, round: u64) -> Vec<Vec3> {
        match self.kind(round) {
            "IFCPOLYLOOP" => {
                let corners = self.value(round, 0).list().iter();
                corners.map(|p| self.point(p)).collect()
            }
            "IFCEDGELOOP" => {
                let edges = self.value(round, 0).references();
                let corner = edges.filter_map(|oriented| {
                    let edge = self.value(oriented, 2).reference()?;
                    let backwards = *self.value(oriented, 3) == Value::Word("F".into());
                    let vertex = self.value(edge, usize::from(backwards)).reference()?;
                    Some(self.point(self.value(vertex, 0)))
                });
                corner.collect()
            }
            _ => vec![],
        }
    }

    fn operator(&self, id: u64) -> Frame {
        let direction = |i| self.direction(self.value(id, i));
        let x = direction(0).unwrap_or([1.0, 0.0, 0.0]);
        let z = direction(4);
        let y = direction(1).unwrap_or_else(|| {
            let z = z.unwrap_or([0.0, 0.0, 1.0]);
            unit(cross(z, x)).unwrap_or([0.0, 1.0, 0.0])
        });
        let z = z.unwrap_or_else(|| cross(x, y));
        let scale = self.value(id, 3).number().unwrap_or(1.0);
        let other = |i: usize| match self.kind(id) {
            "IFCCARTESIANTRANSFORMATIONOPERATOR3DNONUNIFORM" => {
                self.value(id, i).number().unwrap_or(scale)
            }
            _ => scale,
        };
        let (sy, sz) = (other(5), other(6));
        Frame {
            axes: [x.map(|v| v * scale), y.map(|v| v * sy), z.map(|v| v * sz)],
            origin: self.point(self.value(id, 2)),
        }
    }

    /// Outlines, each with the holes in it.
    fn profile(&self, id: u64, depth: usize) -> Vec<(Loop, Vec<Loop>)> {
        if depth > 8 {
            return vec![];
        }
        let size = |i: usize| self.length(id, i).unwrap_or(0.0);
        let one = |outline: Loop| vec![(outline, vec![])];
        let closed = |value: &Value| self.curve(value.reference()?, 0);
        let shape = match self.kind(id) {
            "IFCARBITRARYCLOSEDPROFILEDEF" => {
                return closed(self.value(id, 2)).map_or(vec![], one);
            }
            "IFCARBITRARYPROFILEDEFWITHVOIDS" => {
                let Some(outline) = closed(self.value(id, 2)) else {
                    return vec![];
                };
                let holes = self.value(id, 3).list().iter().filter_map(closed);
                return vec![(outline, holes.collect())];
            }
            "IFCCOMPOSITEPROFILEDEF" => {
                let inner = self.value(id, 2).references();
                return inner.flat_map(|p| self.profile(p, depth + 1)).collect();
            }
            "IFCDERIVEDPROFILEDEF" | "IFCMIRROREDPROFILEDEF" => {
                let Some(parent) = self.value(id, 2).reference() else {
                    return vec![];
                };
                let operator = self.value(id, 3).reference();
                let frame = match operator {
                    Some(o) => self.operator(o),
                    None => Frame {
                        axes: [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                        origin: [0.0; 3],
                    },
                };
                return self
                    .profile(parent, depth + 1)
                    .into_iter()
                    .map(|(o, holes)| {
                        let holes = holes.into_iter().map(|h| moved(&frame, h));
                        (moved(&frame, o), holes.collect())
                    })
                    .collect();
            }
            "IFCRECTANGLEPROFILEDEF" | "IFCROUNDEDRECTANGLEPROFILEDEF" => {
                one(centred(size(3), size(4)))
            }
            "IFCRECTANGLEHOLLOWPROFILEDEF" => {
                let (x, y, wall) = (size(3), size(4), size(5));
                vec![(centred(x, y), vec![centred(x - 2.0 * wall, y - 2.0 * wall)])]
            }
            "IFCCIRCLEPROFILEDEF" => one(ellipse(size(3), size(3))),
            "IFCELLIPSEPROFILEDEF" => one(ellipse(size(3), size(4))),
            "IFCCIRCLEHOLLOWPROFILEDEF" => {
                let (outer, inner) = (size(3), size(3) - size(4));
                vec![(ellipse(outer, outer), vec![ellipse(inner, inner)])]
            }
            "IFCISHAPEPROFILEDEF" => {
                let (x, y, web, flange) = (size(3) / 2.0, size(4) / 2.0, size(5) / 2.0, size(6));
                let quarter = [(x, -y), (x, flange - y), (web, flange - y)];
                let right = quarter
                    .into_iter()
                    .chain(quarter.into_iter().rev().map(|(x, y)| (x, -y)));
                let right: Vec<_> = right.collect();
                let left = right.iter().rev().map(|(x, y)| (-x, *y));
                let all = right.iter().copied().chain(left.collect::<Vec<_>>());
                one(all.map(|(x, y)| Point2::new(x, y)).collect())
            }
            "IFCTSHAPEPROFILEDEF" => {
                let (y, x, web, flange) = (size(3) / 2.0, size(4) / 2.0, size(5) / 2.0, size(6));
                one(points(&[
                    (-web, -y),
                    (web, -y),
                    (web, y - flange),
                    (x, y - flange),
                    (x, y),
                    (-x, y),
                    (-x, y - flange),
                    (-web, y - flange),
                ]))
            }
            "IFCLSHAPEPROFILEDEF" => {
                let (y, t) = (size(3) / 2.0, size(5));
                let x = self.length(id, 4).map_or(y, |w| w / 2.0);
                one(points(&[
                    (-x, -y),
                    (x, -y),
                    (x, t - y),
                    (t - x, t - y),
                    (t - x, y),
                    (-x, y),
                ]))
            }
            "IFCUSHAPEPROFILEDEF" => {
                let (y, x, web, flange) = (size(3) / 2.0, size(4) / 2.0, size(5), size(6));
                one(points(&[
                    (-x, -y),
                    (x, -y),
                    (x, flange - y),
                    (web - x, flange - y),
                    (web - x, y - flange),
                    (x, y - flange),
                    (x, y),
                    (-x, y),
                ]))
            }
            _ => return vec![],
        };
        let frame = self.axes(self.value(id, 2).reference());
        let shape = shape.into_iter().map(|(o, holes)| {
            let holes = holes.into_iter().map(|h| moved(&frame, h));
            (moved(&frame, o), holes.collect())
        });
        shape.collect()
    }

    /// Points along a curve in two dimensions.
    fn curve(&self, id: u64, depth: usize) -> Option<Vec<Point2>> {
        if depth > 8 {
            return None;
        }
        let flat = |p: Vec3| Point2::new(p[0], p[1]);
        Some(match self.kind(id) {
            "IFCPOLYLINE" => {
                let points = self.value(id, 0).list().iter();
                points.map(|p| flat(self.point(p))).collect()
            }
            "IFCINDEXEDPOLYCURVE" => {
                let all: Vec<_> = self.point_list(id).into_iter().map(flat).collect();
                let Value::List(segments) = self.value(id, 1) else {
                    return Some(all);
                };
                let mut points: Vec<Point2> = vec![];
                for segment in segments {
                    let Value::Typed(kind, inner) = segment else {
                        return None;
                    };
                    let on = inner.first()?.list().iter().filter_map(index);
                    let on: Option<Vec<_>> = on.map(|i| all.get(i).copied()).collect();
                    let mut on = on?;
                    if let ("IFCARCINDEX", [a, b, c]) = (kind.as_str(), &on[..]) {
                        on = Line2::through(*a, *b, *c).points();
                    }
                    points.pop();
                    points.extend(on);
                }
                points
            }
            "IFCCOMPOSITECURVE" => {
                let mut points: Vec<Point2> = vec![];
                for segment in self.value(id, 0).references() {
                    let mut on = self.curve(self.value(segment, 2).reference()?, depth + 1)?;
                    if *self.value(segment, 1) == Value::Word("F".into()) {
                        on.reverse();
                    }
                    points.pop();
                    points.extend(on);
                }
                points
            }
            "IFCCIRCLE" => {
                let frame = self.axes(self.value(id, 0).reference());
                moved(&frame, ellipse(self.length(id, 1)?, self.length(id, 1)?))
            }
            "IFCELLIPSE" => {
                let frame = self.axes(self.value(id, 0).reference());
                moved(&frame, ellipse(self.length(id, 1)?, self.length(id, 2)?))
            }
            "IFCTRIMMEDCURVE" => self.trimmed(id)?,
            _ => return None,
        })
    }

    fn trimmed(&self, id: u64) -> Option<Vec<Point2>> {
        let basis = self.value(id, 0).reference()?;
        let forwards = *self.value(id, 3) != Value::Word("F".into());
        let number = |i: usize| self.value(id, i).list().iter().find_map(Value::number);
        let point = |i: usize| {
            let at = self.value(id, i).references().next()?;
            let [x, y, _] = self.point(&Value::Ref(at));
            Some(Point2::new(x, y))
        };
        if self.kind(basis) == "IFCLINE" {
            let start = self.point(self.value(basis, 0));
            let vector = self.value(basis, 1).reference()?;
            let along = self.direction(self.value(vector, 0))?;
            let length = self.length(vector, 1)?;
            let at = |i| {
                let by = number(i)? * length;
                Some(Point2::new(
                    start[0] + along[0] * by,
                    start[1] + along[1] * by,
                ))
            };
            return Some(vec![
                point(1).or_else(|| at(1))?,
                point(2).or_else(|| at(2))?,
            ]);
        }
        let frame = self.axes(self.value(basis, 0).reference());
        let x = self.length(basis, 1)?;
        let y = match self.kind(basis) {
            "IFCCIRCLE" => x,
            "IFCELLIPSE" => self.length(basis, 2)?,
            _ => return None,
        };
        let back = invert(&frame);
        let angle = |i| {
            if let Some(angle) = number(i) {
                return Some(angle * self.turn);
            }
            let p = point(i)?;
            let [u, v, _] = back.apply([p.x, p.y, 0.0]);
            Some((v / y).atan2(u / x))
        };
        let (from, to) = (angle(1)?, angle(2)?);
        let mut sweep = if forwards { to - from } else { from - to }.rem_euclid(TAU);
        if sweep < 1e-9 {
            sweep = TAU;
        }
        let count = (sweep / (PI / 24.0)).ceil().max(2.0) as u32;
        let sweep = if forwards { sweep } else { -sweep };
        let on = (0..=count).map(|i| {
            let (sin, cos) = (from + sweep * f64::from(i) / f64::from(count)).sin_cos();
            Point2::new(x * cos, y * sin)
        });
        Some(moved(&frame, on.collect()))
    }
}

/// Where something is in a list that counts from one.
fn index(value: &Value) -> Option<usize> {
    (value.number()? as usize).checked_sub(1)
}

fn points(all: &[(f64, f64)]) -> Loop {
    all.iter().map(|(x, y)| Point2::new(*x, *y)).collect()
}

fn rectangle(x: f64, y: f64, to_x: f64, to_y: f64) -> Loop {
    points(&[(x, y), (to_x, y), (to_x, to_y), (x, to_y)])
}

fn centred(x: f64, y: f64) -> Loop {
    rectangle(-x / 2.0, -y / 2.0, x / 2.0, y / 2.0)
}

fn ellipse(x: f64, y: f64) -> Loop {
    let corner = |i| {
        let (sin, cos) = (TAU * f64::from(i) / 32.0).sin_cos();
        Point2::new(x * cos, y * sin)
    };
    (0..32).map(corner).collect()
}

fn moved(frame: &Frame, points: Loop) -> Loop {
    let points = points.into_iter().map(|p| {
        let [x, y, _] = frame.apply([p.x, p.y, 0.0]);
        Point2::new(x, y)
    });
    points.collect()
}

/// The way back from a frame that does not scale.
pub fn invert(frame: &Frame) -> Frame {
    let [x, y, z] = frame.axes;
    let back = Frame {
        axes: [0, 1, 2].map(|i| [x[i], y[i], z[i]]),
        origin: [0.0; 3],
    };
    Frame {
        origin: back.turn(frame.origin.map(|v| -v)),
        ..back
    }
}

/// A flat shape moved through space.
fn extrude(frame: &Frame, outline: Loop, holes: Vec<Loop>, by: Vec3) -> Vec<Shape> {
    let Some(outline) = tidy(outline) else {
        return vec![];
    };
    let holes: Vec<_> = holes.into_iter().filter_map(tidy).collect();
    let by = frame.turn(by);
    let facing = cross(frame.axes[0], frame.axes[1]);
    let sideways = by[0].hypot(by[1]);
    if sideways < 1e-4 * by[2].abs() && facing[0].hypot(facing[1]) < 1e-6 * facing[2].abs() {
        let turn = |l: Loop| {
            let mut l = moved(frame, l);
            if area(&l) < 0.0 {
                l.reverse();
            }
            l
        };
        let ends = [frame.origin[2], frame.origin[2] + by[2]];
        return vec![Shape::Upright {
            outline: turn(outline),
            holes: holes.into_iter().map(turn).collect(),
            low: ends[0].min(ends[1]),
            high: ends[0].max(ends[1]),
        }];
    }
    let mut points = vec![];
    let mut faces = vec![];
    let (mut near, mut far) = (vec![], vec![]);
    for (i, mut l) in std::iter::once(outline).chain(holes).enumerate() {
        // Holes run the other way round.
        if (area(&l) > 0.0) != (i == 0) {
            l.reverse();
        }
        let (from, count) = (points.len(), l.len());
        let corners: Vec<_> = l.iter().map(|p| frame.apply([p.x, p.y, 0.0])).collect();
        points.extend(&corners);
        points.extend(corners.iter().map(|p| [0, 1, 2].map(|i| p[i] + by[i])));
        near.push((from..from + count).rev().collect::<Vec<_>>());
        far.push((from + count..from + 2 * count).collect::<Vec<_>>());
        for i in 0..count {
            let (a, b) = (from + i, from + (i + 1) % count);
            faces.push(vec![vec![a, b, b + count, a + count]]);
        }
    }
    faces.push(near);
    faces.push(far);
    let mesh = Mesh::new(&points, faces);
    mesh.map_or(vec![], |m| {
        m.upright().unwrap_or_else(|| vec![Shape::Mesh(m)])
    })
}

/// The line or arc that all of some points are on.
fn one_line(points: &[Point2]) -> Option<Line2> {
    let (first, last) = (*points.first()?, *points.last()?);
    let straight = Line2::new(first, last);
    if straight.length() < 1.0 {
        return None;
    }
    if points.iter().all(|p| straight.left_of(*p).abs() < 0.5) {
        return Some(straight);
    }
    // An arc that all of the points are on.
    let arc = Line2::through(first, points[points.len() / 2], last);
    let (centre, radius) = arc.circle()?;
    let off = |p: &Point2| (Line2::new(centre, *p).length() - radius).abs();
    points.iter().all(|p| off(p) < 1.0).then_some(arc)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ON_ITS_SIDE: Frame = Frame {
        axes: [[0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]],
        origin: [100.0, 0.0, 0.0],
    };

    #[test]
    fn a_box_on_its_side_is_still_upright() {
        // Drawn as it looks from the side, and pushed along x.
        let shapes = extrude(
            &ON_ITS_SIDE,
            rectangle(0.0, 0.0, 400.0, 3000.0),
            vec![],
            [0.0, 0.0, 5000.0],
        );
        let [
            Shape::Upright {
                outline, low, high, ..
            },
        ] = &shapes[..]
        else {
            panic!("{shapes:?}");
        };
        assert_eq!((*low, *high), (0.0, 3000.0));
        assert!((area(outline) - 5000.0 * 400.0).abs() < 1e-6);
        assert!(outline.iter().all(|p| (100.0..=5100.0).contains(&p.x)));
    }

    #[test]
    fn a_gable_stays_a_mesh() {
        let gable = points(&[(0.0, 0.0), (400.0, 0.0), (200.0, 300.0)]);
        let shapes = extrude(&ON_ITS_SIDE, gable, vec![], [0.0, 0.0, 5000.0]);
        let [Shape::Mesh(mesh)] = &shapes[..] else {
            panic!("{shapes:?}");
        };
        assert_eq!(mesh.heights(), [0.0, 300.0]);
        assert!((area(&mesh.hull().unwrap()) - 2e6).abs() < 1e-6);
        // Both slopes are on top, so the rim is the whole rectangle.
        let rim = mesh.top_rim().unwrap();
        assert_eq!(rim.len(), 1);
        assert_eq!(rim[0].len(), 6);
    }

    #[test]
    fn needless_corners_go() {
        let square = points(&[
            (0.0, 0.0),
            (50.0, 0.0),
            (100.0, 0.0),
            (100.0, 100.0),
            (0.0, 100.0),
            (0.0, 0.0),
        ]);
        let left = tidy(square).unwrap();
        assert_eq!((left.len(), area(&left)), (4, 10_000.0));
        assert_eq!(tidy(points(&[(0.0, 0.0), (9.0, 0.0), (20.0, 0.0)])), None);
    }

    #[test]
    fn frames_can_be_undone() {
        let there = Frame {
            origin: [5.0, -3.0, 9.0],
            ..ON_ITS_SIDE
        };
        let p = invert(&there).apply(there.apply([1.0, 2.0, 3.0]));
        assert!(minus(p, [1.0, 2.0, 3.0]).iter().all(|v| v.abs() < 1e-12));
    }

    /// A block a metre long and 200 mm wide, with the heights of its top at each
    /// end, and how far its top is to one side.
    fn block(tops: [f64; 2], lean: f64) -> Mesh {
        let [a, b] = tops;
        let points = [
            [0.0, 0.0, 0.0],
            [1000.0, 0.0, 0.0],
            [1000.0, 200.0, 0.0],
            [0.0, 200.0, 0.0],
            [0.0, lean, a],
            [1000.0, lean, b],
            [1000.0, 200.0 + lean, b],
            [0.0, 200.0 + lean, a],
        ];
        let faces = [
            [0, 3, 2, 1],
            [4, 5, 6, 7],
            [0, 1, 5, 4],
            [1, 2, 6, 5],
            [2, 3, 7, 6],
            [3, 0, 4, 7],
        ];
        Mesh::new(&points, faces.map(|f| vec![f.to_vec()]).to_vec()).unwrap()
    }

    #[test]
    fn steep_tops_slope_and_leaning_sides_do_not() {
        assert_eq!(block([3000.0; 2], 0.0).top(3000.0), (200_000.0, false));
        assert!(block([3000.0, 3500.0], 0.0).top(3500.0).1);
        // At 76 degrees, and leaning by 14.
        assert!(block([3000.0, 7000.0], 0.0).top(7000.0).1);
        assert_eq!(block([3000.0; 2], 750.0).top(3000.0), (200_000.0, false));
        assert!((block([3000.0; 2], 0.0).volume() - 6e8).abs() < 1.0);
    }
}
