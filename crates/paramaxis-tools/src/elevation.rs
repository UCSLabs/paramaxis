//! Elevations and sections: what lies on their planes, and levels in them.

use glam::DVec2;
use paramaxis_core::{
    BuildingModel, Category, Coat, Color, ElementId, Facing, Hatch, Line2, Point2, Prism,
    SectionStep, Sight, SlabShape, Texture, WallShape,
};

use crate::geometry::{direction, point, vec};

/// An upright plane that a view is drawn on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plane {
    /// Where the view's horizontal coordinate is zero.
    origin: DVec2,
    /// Direction the view looks in.
    forward: DVec2,
}

impl Plane {
    /// The named elevation: the south one looks north, at the south side.
    pub fn facing(facing: Facing) -> Self {
        let forward = match facing {
            Facing::North => DVec2::NEG_Y,
            Facing::East => DVec2::NEG_X,
            Facing::South => DVec2::Y,
            Facing::West => DVec2::X,
        };
        Self {
            origin: DVec2::ZERO,
            forward,
        }
    }

    /// A section along a line, looking to the left of it.
    pub fn section(line: Line2) -> Self {
        Self {
            origin: vec(line.start),
            forward: direction(line).perp(),
        }
    }

    /// The same view, starting further on.
    pub fn moved(&self, beyond: f64) -> Self {
        Self {
            origin: self.origin + self.forward * beyond,
            ..*self
        }
    }

    fn right(&self) -> DVec2 {
        -self.forward.perp()
    }

    /// Direction the view looks in, as a plan vector.
    pub fn forward(&self) -> (f64, f64) {
        self.forward.into()
    }

    /// How far right a point appears.
    pub fn across(&self, p: Point2) -> f64 {
        (vec(p) - self.origin).dot(self.right())
    }

    /// How far beyond the plane a point is.
    pub fn beyond(&self, p: Point2) -> f64 {
        (vec(p) - self.origin).dot(self.forward)
    }

    /// The point in plan that is `across` to the right and `beyond` the plane.
    pub fn point(&self, across: f64, beyond: f64) -> Point2 {
        point(self.origin + self.right() * across + self.forward * beyond)
    }

    /// How far along a line in plan the place is that shows `across` this view,
    /// or `None` if the line is seen end on.
    pub fn meets(&self, line: Line2, across: f64) -> Option<f64> {
        let along = direction(line).dot(self.right());
        (along.abs() > 1e-4).then(|| (across - self.across(line.start)) / along)
    }

    /// Where the plane crosses an outline in plan, as pairs of entry and exit.
    fn crossings(&self, outlines: &[&[Point2]]) -> Vec<(f64, f64)> {
        let mut at: Vec<f64> = vec![];
        for outline in outlines {
            let next = outline.iter().cycle().skip(1);
            for (a, b) in outline.iter().zip(next) {
                // Rounding must not put the ends of an edge that is along the
                // plane, such as a ridge, on either side of it.
                let [p, q] = [a, b].map(|p| {
                    let beyond = self.beyond(*p);
                    if beyond.abs() < 0.01 { 0.0 } else { beyond }
                });
                if (p > 0.0) != (q > 0.0) {
                    let part = p / (p - q);
                    at.push(self.across(*a) * (1.0 - part) + self.across(*b) * part);
                }
            }
        }
        at.sort_by(f64::total_cmp);
        let (pairs, _) = at.as_chunks::<2>();
        pairs.iter().map(|[a, b]| (*a, *b)).collect()
    }
}

/// Part of an element where a section cuts through it.
#[derive(Debug, Clone, PartialEq)]
pub struct CutFace {
    pub id: ElementId,
    /// Corners, each as a distance across the view and an elevation.
    pub outline: Vec<(f64, f64)>,
    /// How far beyond the plane it is cut.
    pub beyond: f64,
}

impl CutFace {
    fn within(self, step: &SectionStep) -> Option<Self> {
        let outline = clipped(&self.outline, step);
        let first = outline.first()?.0;
        let is_wide = outline.iter().any(|p| (p.0 - first).abs() > 1e-6);
        is_wide.then_some(Self {
            outline,
            beyond: step.beyond,
            ..self
        })
    }

    /// A shape with upright sides. Heights are given at the left and the right.
    fn new(id: ElementId, (a, b): (f64, f64), low: [f64; 2], high: [f64; 2]) -> Self {
        Self {
            id,
            outline: vec![(a, low[0]), (b, low[1]), (b, high[1]), (a, high[0])],
            beyond: 0.0,
        }
    }

    pub fn contains(&self, across: f64, elevation: f64) -> bool {
        let next = self.outline.iter().cycle().skip(1);
        let sides = self.outline.iter().zip(next);
        let crossed = sides.filter(|((ax, ay), (bx, by))| {
            (*ay > elevation) != (*by > elevation)
                && across < ax + (bx - ax) * (elevation - ay) / (by - ay)
        });
        crossed.count() % 2 == 1
    }
}

/// Everything solid that a section with several parts passes through.
pub fn stepped_faces(
    model: &BuildingModel,
    plane: &Plane,
    steps: &[SectionStep],
    sight: Sight,
) -> Vec<CutFace> {
    if is_straight(steps) {
        return cut_faces(model, plane, sight);
    }
    let parts = steps.iter().flat_map(|step| {
        let faces = cut_faces(model, &plane.moved(step.beyond), sight);
        faces.into_iter().filter_map(|f| f.within(step))
    });
    parts.collect()
}

/// What all that is made of.
pub fn stepped_layers(model: &BuildingModel, plane: &Plane, steps: &[SectionStep]) -> CutLayers {
    if is_straight(steps) {
        return cut_layers(model, plane);
    }
    let mut all = CutLayers::default();
    for step in steps {
        let found = cut_layers(model, &plane.moved(step.beyond));
        let faces = found.faces.into_iter();
        all.faces
            .extend(faces.filter_map(|(f, coat)| Some((f.within(step)?, coat))));
        let joints = found.joints.into_iter().filter_map(|(id, [a, b])| {
            let [a, b] = clipped(&[a, b], step)[..] else {
                return None;
            };
            Some((id, [a, b]))
        });
        all.joints.extend(joints);
    }
    all
}

fn is_straight(steps: &[SectionStep]) -> bool {
    steps.iter().all(|s| s.beyond == 0.0)
}

/// What is left of a shape, or of a line with two ends, between the ends of
/// part of a section.
fn clipped(outline: &[(f64, f64)], step: &SectionStep) -> Vec<(f64, f64)> {
    let mut left = outline.to_vec();
    for (edge, side) in [(step.from, 1.0), (step.to, -1.0)] {
        let depth = |p: &(f64, f64)| (p.0 - edge) * side;
        let is_line = left.len() == 2;
        let mut kept = vec![];
        for (i, a) in left.iter().enumerate() {
            let b = &left[(i + 1) % left.len()];
            let (from, to) = (depth(a), depth(b));
            if from >= 0.0 {
                kept.push(*a);
            }
            if (from > 0.0 && to < 0.0 || from < 0.0 && to > 0.0) && !(is_line && i == 1) {
                let part = from / (from - to);
                kept.push((edge, a.1 + (b.1 - a.1) * part));
            }
        }
        left = kept;
    }
    left
}

/// Everything solid that a section passes through.
pub fn cut_faces(model: &BuildingModel, plane: &Plane, sight: Sight) -> Vec<CutFace> {
    let mut faces = vec![];
    let solid = model.walls().iter().filter(|(_, w)| !w.is_in_parts());
    for (id, wall) in solid {
        wall_faces(*id, wall, plane, &mut faces);
    }
    for (id, slab) in model.slabs() {
        slab_faces(*id, slab, plane, &mut faces);
    }
    for (id, component) in model.components() {
        for prism in component.parts_at(sight) {
            prism_faces(*id, prism, plane, &mut faces);
        }
    }
    faces
}

fn prism_faces(id: ElementId, prism: &Prism, plane: &Plane, faces: &mut Vec<CutFace>) {
    if prism.top.is_some() {
        faces.extend(leaning_faces(id, prism, plane));
        return;
    }
    for across in plane.crossings(&[&prism.outline]) {
        let rises = [across.0, across.1].map(|x| prism.rise_at(plane.point(x, 0.0)));
        let low = rises.map(|rise| prism.low + rise);
        let high = rises.map(|rise| prism.high + rise);
        faces.push(CutFace::new(id, across, low, high));
    }
}

fn wall_faces(id: ElementId, wall: &WallShape, plane: &Plane, faces: &mut Vec<CutFace>) {
    let Some(courses) = wall.courses() else {
        return body_faces(id, wall, plane, faces);
    };
    // One outline for what is one above the other, with a step where a reveal
    // starts or stops: up its left, and up its right.
    let mut stacks: Vec<[Vec<(f64, f64)>; 2]> = vec![];
    for course in &courses {
        let mut own = vec![];
        body_faces(id, course, plane, &mut own);
        for face in own {
            let [a, b, c, d] = face.outline[..] else {
                continue;
            };
            let on = |[left, right]: &&mut [Vec<(f64, f64)>; 2]| {
                let (l, r) = (left[left.len() - 1], right[right.len() - 1]);
                let level = [l.1, r.1].iter().all(|z| (z - a.1).abs() < 1e-6);
                level && l.0 < b.0 && a.0 < r.0
            };
            match stacks.iter_mut().find(on) {
                Some([left, right]) => {
                    for (side, [low, high]) in [(left, [a, d]), (right, [b, c])] {
                        if (side[side.len() - 1].0 - low.0).abs() < 1e-6 {
                            side.pop();
                        } else {
                            side.push(low);
                        }
                        side.push(high);
                    }
                }
                None => stacks.push([vec![a, d], vec![b, c]]),
            }
        }
    }
    faces.extend(stacks.into_iter().map(|[left, mut outline]| {
        outline.extend(left.into_iter().rev());
        CutFace {
            id,
            outline,
            beyond: 0.0,
        }
    }));
}

fn body_faces(id: ElementId, wall: &WallShape, plane: &Plane, faces: &mut Vec<CutFace>) {
    for piece in wall.pieces() {
        for across in plane.crossings(&[&piece.outline()]) {
            let tops = [across.0, across.1].map(|x| {
                let along = wall
                    .geometry
                    .location_line
                    .distance_along(plane.point(x, 0.0));
                (wall.top_at(along), wall.foot_at(along))
            });
            let (tops, feet) = (tops.map(|t| t.0), tops.map(|t| t.1));
            let lowest = piece.foot[0].min(piece.foot[1]);
            let highest = piece.top[0].max(piece.top[1]);
            faces.extend(piece.solid.iter().map(|(low, high)| {
                let reaches = *high >= highest - 1e-6;
                let high = if reaches { tops } else { [*high; 2] };
                let low = match *low <= lowest + 1e-6 {
                    true => feet,
                    false => [*low; 2],
                };
                CutFace::new(id, across, low, high)
            }));
        }
    }
}

fn slab_faces(id: ElementId, slab: &SlabShape, plane: &Plane, faces: &mut Vec<CutFace>) {
    for face in &slab.faces {
        let crossings = |up: f64| {
            let outline: Vec<_> = face.corners_up(up).iter().map(|(p, _)| *p).collect();
            plane.crossings(&[&outline])
        };
        let height = |x: f64| slab.bottom + face.height_at(plane.point(x, 0.0));
        let (mut under, mut over) = (crossings(0.0), crossings(slab.thickness));
        if under.len() != over.len() {
            // Through the end of an opening that leans: as it is half way up.
            under = crossings(slab.thickness / 2.0);
            over.clone_from(&under);
        }
        for ((a, b), (c, d)) in under.into_iter().zip(over) {
            let outline = vec![
                (a, height(a)),
                (b, height(b)),
                (d, height(d) + slab.thickness),
                (c, height(c) + slab.thickness),
            ];
            faces.push(CutFace {
                id,
                outline,
                beyond: 0.0,
            });
        }
    }
    if slab.faces.is_empty() {
        let loops: Vec<_> = slab.loops.iter().map(|l| &l[..]).collect();
        for across in plane.crossings(&loops) {
            faces.push(CutFace::new(id, across, [slab.bottom; 2], [slab.top; 2]));
        }
    }
}

/// The layers of the walls, floors, ceilings and roofs that a section cuts.
#[derive(Debug, Clone, Default)]
pub struct CutLayers {
    /// Each with how it looks, if a material says.
    pub faces: Vec<(CutFace, Option<Coat>)>,
    /// Where one meets the next, as distances across the view and elevations.
    pub joints: Vec<(ElementId, [(f64, f64); 2])>,
}

/// What the things that a section passes through are made of.
pub fn cut_layers(model: &BuildingModel, plane: &Plane) -> CutLayers {
    let mut found = CutLayers::default();
    let mut add = |layers: Vec<(Vec<CutFace>, Option<Coat>)>| {
        for pair in layers.windows(2) {
            for (a, b) in pair[0]
                .0
                .iter()
                .flat_map(|a| pair[1].0.iter().map(move |b| (a, b)))
            {
                found.joints.extend(joint(a, b).map(|line| (a.id, line)));
            }
        }
        for (faces, coat) in layers {
            found.faces.extend(faces.into_iter().map(|f| (f, coat)));
        }
    };
    for (id, wall) in model.walls() {
        // One that leans can be cut where its foot is not.
        if !wall.is_leaning() && plane.crossings(&[&wall.outline()]).is_empty() {
            continue;
        }
        let layers = wall.each_layer().into_iter().map(|(layer, coat)| {
            let mut faces = vec![];
            match layer.solids(*id) {
                Some(solids) => {
                    for prism in &solids.prisms {
                        prism_faces(*id, prism, plane, &mut faces);
                    }
                }
                None => wall_faces(*id, &layer, plane, &mut faces),
            }
            (faces, coat)
        });
        add(layers.collect());
    }
    for (id, slab) in model.slabs() {
        let loops: Vec<_> = slab.loops.iter().map(|l| &l[..]).collect();
        if plane.crossings(&loops).is_empty() {
            continue;
        }
        let layers = slab.each_layer().into_iter().map(|(layer, coat)| {
            let mut faces = vec![];
            slab_faces(*id, &layer, plane, &mut faces);
            (faces, coat)
        });
        add(layers.collect());
    }
    let ground = model.components().iter();
    let ground = ground.filter(|(_, c)| c.category == Category::Topography);
    for (id, component) in ground {
        let mut faces = vec![];
        for prism in &component.prisms {
            prism_faces(*id, prism, plane, &mut faces);
        }
        let faces = side_by_side(faces).into_iter();
        found.faces.extend(faces.map(|f| (f, Some(SOIL))));
    }
    found
}

/// What is under the ground.
const SOIL: Coat = Coat {
    color: Color {
        r: 176,
        g: 152,
        b: 124,
    },
    texture: Texture::Plain,
    hatch: Hatch::Earth,
    face: Hatch::None,
};

/// Joins shapes with upright sides that go on where another stops, so that
/// none is too narrow to show what it is filled with.
fn side_by_side(mut faces: Vec<CutFace>) -> Vec<CutFace> {
    const SAME: f64 = 0.01;
    faces.retain(|f| f.outline.len() == 4 && f.outline[1].0 - f.outline[0].0 > 1e-6);
    faces.sort_by(|a, b| a.outline[0].0.total_cmp(&b.outline[0].0));
    let near = |p: (f64, f64), q: (f64, f64)| (p.0 - q.0).abs() < SAME && (p.1 - q.1).abs() < SAME;
    // The undersides, and the tops, from left to right.
    let mut runs: Vec<[Vec<(f64, f64)>; 2]> = vec![];
    let id = faces.first().map(|f| f.id);
    for face in &faces {
        let [a, b, c, d] = face.outline[..] else {
            continue;
        };
        let ends = |[low, high]: &[Vec<(f64, f64)>; 2]| {
            low.last().is_some_and(|p| near(*p, a)) && high.last().is_some_and(|p| near(*p, d))
        };
        match runs.iter_mut().find(|run| ends(run)) {
            Some([low, high]) => {
                low.push(b);
                high.push(c);
            }
            None => runs.push([vec![a, b], vec![d, c]]),
        }
    }
    let joined = runs.into_iter().zip(id.into_iter().cycle());
    let joined = joined.map(|([mut outline, high], id)| {
        outline.extend(high.into_iter().rev());
        CutFace {
            id,
            outline,
            beyond: 0.0,
        }
    });
    joined.collect()
}

/// The side that two faces share, if they do.
fn joint(a: &CutFace, b: &CutFace) -> Option<[(f64, f64); 2]> {
    const SAME: f64 = 0.01;
    let sides = |f: &CutFace| {
        let next = f.outline.iter().cycle().skip(1);
        let sides = f.outline.iter().copied().zip(next.copied());
        sides.collect::<Vec<_>>()
    };
    let near = |p: (f64, f64), q: (f64, f64)| (p.0 - q.0).abs() < SAME && (p.1 - q.1).abs() < SAME;
    let theirs = sides(b);
    sides(a).into_iter().find_map(|(p, q)| {
        theirs.iter().find_map(|(r, s)| {
            if near(p, *s) && near(q, *r) && !near(p, q) {
                return Some([p, q]);
            }
            let is_upright = |p: (f64, f64), q: (f64, f64)| (p.0 - q.0).abs() < SAME;
            if !is_upright(p, q) || !is_upright(*r, *s) || !is_upright(p, *r) {
                return None;
            }
            let low = p.1.min(q.1).max(r.1.min(s.1));
            let high = p.1.max(q.1).min(r.1.max(s.1));
            (high - low > SAME).then_some([(p.0, low), (p.0, high)])
        })
    })
}

/// Where a section cuts something that leans or tapers, a slice at a time.
fn leaning_faces(id: ElementId, prism: &Prism, plane: &Plane) -> Vec<CutFace> {
    const SLICES: u32 = 12;
    let height = |i: u32| prism.low + (prism.high - prism.low) * f64::from(i) / f64::from(SLICES);
    let spans = (0..=SLICES).map(|i| {
        let at = height(i);
        (at, plane.crossings(&[&prism.outline_at(at)]))
    });
    let spans: Vec<_> = spans.collect();
    let slices = spans.windows(2).flat_map(|w| {
        let [(low, under), (high, over)] = [&w[0], &w[1]];
        // Where it comes or goes between two heights, that slice is left out.
        let pairs = match under.len() == over.len() {
            true => under.iter().zip(over).collect(),
            false => vec![],
        };
        let face = |((a, b), (c, d)): (&(f64, f64), &(f64, f64))| CutFace {
            id,
            outline: vec![(*a, *low), (*b, *low), (*d, *high), (*c, *high)],
            beyond: 0.0,
        };
        pairs.into_iter().map(face).collect::<Vec<_>>()
    });
    slices.collect()
}

/// Left and right, then bottom and top, of everything built, as seen on a plane.
pub fn extent(model: &BuildingModel, plane: &Plane) -> Option<[(f64, f64); 2]> {
    let walls = model.walls().values().flat_map(|w| {
        let heights = [w.geometry.base_elevation, w.highest()];
        w.outline().into_iter().zip(heights.into_iter().cycle())
    });
    let slabs = model.slabs().values().flat_map(|s| {
        let points = s.loops.iter().flatten().copied();
        points.zip([s.bottom, s.top].into_iter().cycle())
    });
    let components = model.components().values().flat_map(|c| &c.prisms);
    let components = components.flat_map(|p| {
        let (low, high) = p.extent();
        let heights = [low, high].into_iter().cycle();
        let points = p.outline.iter().chain(p.top_outline());
        points.copied().zip(heights)
    });
    let strokes = model.components().values().flat_map(|c| &c.strokes);
    let strokes = strokes.flatten().copied();
    let built = walls.chain(slabs).chain(components).chain(strokes);
    built.fold(None, |extent, (p, z)| {
        let x = plane.across(p);
        Some(match extent {
            None => [(x, x), (z, z)],
            Some([(a, b), (c, d)]) => [(a.min(x), b.max(x)), (c.min(z), d.max(z))],
        })
    })
}

/// How far beyond a plane the nearest and furthest parts of the building are.
pub fn depths(model: &BuildingModel, plane: &Plane) -> Option<(f64, f64)> {
    let walls = model.walls().values().flat_map(|w| w.outline());
    let slabs = model.slabs().values().flat_map(|s| &s.loops);
    let components = model.components().values().flat_map(|c| &c.prisms);
    let components = components.flat_map(|p| p.outline.iter().chain(p.top_outline()).copied());
    let strokes = model.components().values().flat_map(|c| &c.strokes);
    let strokes = strokes.flatten().map(|(p, _)| *p);
    let points = walls.chain(slabs.flatten().copied()).chain(components);
    let points = points.chain(strokes);
    points.map(|p| plane.beyond(p)).fold(None, |range, d| {
        let (a, b) = range.unwrap_or((d, d));
        Some((a.min(d), b.max(d)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use paramaxis_core::{Category, Document, WallExtent, WallPlacement};

    /// Two walls 200 mm thick and 3 m high running north, at x = 0 and 5 m,
    /// with a floor under both that has a hole between them.
    fn building() -> Document {
        let mut doc = Document::new();
        let wall_type = doc.default_wall_type();
        let floor_type = doc.types_in(Category::Floors)[0];
        doc.transact("Building", |t| {
            let level = t.create_level(None, 0.0)?;
            for x in [0.0, 5000.0] {
                let line = Line2::new(Point2::new(x, 0.0), Point2::new(x, 4000.0));
                let up = WallExtent::Up(3000.0);
                t.create_wall(&WallPlacement::new(wall_type, level, line, up))?;
            }
            let square = |a: f64, b: f64, c: f64, d: f64| {
                vec![
                    Point2::new(a, b),
                    Point2::new(c, b),
                    Point2::new(c, d),
                    Point2::new(a, d),
                ]
            };
            let loops = vec![
                square(-100.0, 0.0, 5100.0, 4000.0),
                square(2000.0, 1000.0, 3000.0, 3000.0),
            ];
            t.create_slab(floor_type, level, 0.0, loops)
        })
        .unwrap();
        doc
    }

    #[test]
    fn sections_cut_walls_and_floors() {
        let model = BuildingModel::new(&building());
        let at = |x, y| Point2::new(x, y);
        let spans = |line| {
            let faces = cut_faces(
                &model,
                &Plane::section(line),
                paramaxis_core::DetailLevel::Fine.into(),
            );
            let span = |f: &CutFace| {
                let [a, _, c, _] = f.outline[..] else {
                    panic!("four corners")
                };
                ((a.0, c.0), (a.1, c.1))
            };
            let mut spans: Vec<_> = faces.iter().map(span).collect();
            spans.sort_by(|a, b| a.0.0.total_cmp(&b.0.0).then(a.1.0.total_cmp(&b.1.0)));
            spans
        };
        // West to east through the hole, looking north, starting 1 m outside.
        assert_eq!(
            spans(Line2::new(at(-1000.0, 2000.0), at(6000.0, 2000.0))),
            [
                ((900.0, 3000.0), (-200.0, 0.0)),
                ((900.0, 1100.0), (0.0, 3000.0)),
                ((4000.0, 6100.0), (-200.0, 0.0)),
                ((5900.0, 6100.0), (0.0, 3000.0)),
            ]
        );
        // The other way round, right and left change places.
        let back = spans(Line2::new(at(6000.0, 2000.0), at(-1000.0, 2000.0)));
        assert_eq!(back[0].0, (900.0, 3000.0));
        assert_eq!(spans(Line2::new(at(0.0, 9000.0), at(1.0, 9000.0))), []);
    }

    #[test]
    fn planes_place_points_as_they_are_seen() {
        let p = Point2::new(1000.0, 7000.0);
        let seen = |facing| {
            let plane = Plane::facing(facing);
            (plane.across(p), plane.beyond(p))
        };
        // Facing north from the south, east is to the right.
        assert_eq!(seen(Facing::South), (1000.0, 7000.0));
        assert_eq!(seen(Facing::North), (-1000.0, -7000.0));
        assert_eq!(seen(Facing::West), (-7000.0, 1000.0));
        assert_eq!(seen(Facing::East), (7000.0, -1000.0));
        for facing in Facing::ALL {
            let plane = Plane::facing(facing);
            assert_eq!(plane.point(plane.across(p), plane.beyond(p)), p);
        }
    }

    #[test]
    fn the_extent_covers_everything() {
        let model = BuildingModel::new(&building());
        let south = extent(&model, &Plane::facing(Facing::South)).unwrap();
        assert_eq!(south, [(-100.0, 5100.0), (-200.0, 3000.0)]);
        let empty = BuildingModel::new(&Document::new());
        assert_eq!(extent(&empty, &Plane::facing(Facing::South)), None);
    }

    #[test]
    fn sections_follow_slopes() {
        let mut doc = building();
        let (level, roofs) = (doc.levels()[0], doc.types_in(Category::Roofs)[0]);
        let walls = doc.instances_of(doc.default_wall_type());
        let rise = std::f64::consts::FRAC_PI_4;
        doc.transact("Roof", |t| {
            // A lean-to rising to the east from x = -500, at 45 degrees.
            let corners = [
                (-500.0, -500.0),
                (5500.0, -500.0),
                (5500.0, 4500.0),
                (-500.0, 4500.0),
            ];
            let boundary = paramaxis_core::Boundary {
                profile: None,
                bulges: vec![],
                loops: vec![corners.map(|(x, y)| Point2::new(x, y)).to_vec()],
                slopes: vec![vec![None, None, None, Some(rise)]],
            };
            let roof = t.create_slab(roofs, level, 3000.0, boundary)?;
            walls.iter().try_for_each(|w| t.attach_top(*w, Some(roof)))
        })
        .unwrap();
        let model = BuildingModel::new(&doc);
        let line = Line2::new(Point2::new(-1000.0, 2000.0), Point2::new(6000.0, 2000.0));
        let faces = cut_faces(
            &model,
            &Plane::section(line),
            paramaxis_core::DetailLevel::Fine.into(),
        );
        let roof = faces.iter().find(|f| f.contains(3500.0, 6200.0)).unwrap();
        assert_eq!(doc.category(roof.id), Ok(Category::Roofs));
        // The eastern wall, 6 m across, rises to the roof 5.5 m in from the eaves.
        let wall = faces.iter().find(|f| f.id == walls[1]).unwrap();
        assert!((wall.outline[2].1 - 8500.0).abs() < 1.0, "{wall:?}");
        assert!(wall.contains(6000.0, 8000.0) && !wall.contains(6000.0, 8600.0));
    }

    #[test]
    fn an_edge_along_a_section_is_on_one_side_of_it() {
        // Its ends are out by less than anyone could mean.
        let line = Line2::new(Point2::new(5.0, -1e3), Point2::new(5.0, 5e3));
        let plane = Plane::section(line);
        let corner = Point2::new;
        let ridge = [corner(5.0 - 1e-7, 0.0), corner(5.0 + 1e-7, 2e3)];
        let left = [corner(-1e3, 2e3), corner(-1e3, 0.0), ridge[0], ridge[1]];
        let right = [corner(1e3, 0.0), corner(1e3, 2e3), ridge[1], ridge[0]];
        let cuts = [left, right].map(|f| plane.crossings(&[&f]));
        let lengths: Vec<_> = cuts.iter().flatten().map(|(a, b)| b - a).collect();
        assert_eq!(lengths.len(), 1, "{cuts:?}");
        assert!((lengths[0] - 2e3).abs() < 1e-3);
    }

    #[test]
    fn layers_meet_at_lines_inside_what_is_cut() {
        use paramaxis_core::{Layer, LayerFunction::*, WallStructure};
        let mut doc = building();
        let plane = Plane::section(Line2::new(
            Point2::new(-1000.0, 2000.0),
            Point2::new(7000.0, 2000.0),
        ));
        let none = cut_layers(&BuildingModel::new(&doc), &plane);
        assert!(none.faces.is_empty() && none.joints.is_empty());
        doc.transact("Layers", |t| {
            let brick = t.add_usual_materials()?[0];
            let (wall, floor) = (t.default_wall_type(), t.types_in(Category::Floors)[0]);
            let outer = Layer {
                material: Some(brick),
                ..Layer::new(Finish, 50.0)
            };
            let core = |width| vec![Layer::new(Structure, width)];
            t.set_structure(
                wall,
                WallStructure::new(vec![outer.clone()], core(150.0), vec![])?,
            )?;
            t.set_structure(floor, WallStructure::new(vec![outer], core(150.0), vec![])?)
        })
        .unwrap();
        let model = BuildingModel::new(&doc);
        let found = cut_layers(&model, &plane);
        // Two walls, and a floor on both sides of its hole.
        assert_eq!((found.faces.len(), found.joints.len()), (8, 4));
        assert_eq!(found.faces.iter().filter(|(_, c)| c.is_some()).count(), 4);
        let upright = |l: &[(f64, f64); 2]| (l[0].0 - l[1].0).abs() < 1e-6;
        let (walls, floors): (Vec<_>, Vec<_>) =
            found.joints.iter().map(|(_, l)| *l).partition(upright);
        // Both walls run north, so their exterior is to the west.
        let at: Vec<_> = walls.iter().map(|l| l[0].0.round()).collect();
        assert_eq!(at, [950.0, 5950.0]);
        assert!(
            walls
                .iter()
                .all(|[a, b]| ((a.1 - b.1).abs() - 3000.0).abs() < 1e-6)
        );
        assert!(
            floors
                .iter()
                .flatten()
                .all(|(_, z)| (z + 50.0).abs() < 1e-6)
        );
        // Together they are as large as the whole.
        let area = |f: &CutFace| {
            let next = f.outline.iter().cycle().skip(1);
            let twice = f
                .outline
                .iter()
                .zip(next)
                .map(|(a, b)| a.0 * b.1 - b.0 * a.1);
            twice.sum::<f64>().abs() / 2.0
        };
        let whole = cut_faces(&model, &plane, paramaxis_core::DetailLevel::Fine.into());
        let whole: f64 = whole.iter().map(area).sum();
        let layers: f64 = found.faces.iter().map(|(f, _)| area(f)).sum();
        assert!((whole - layers).abs() < 1.0, "{whole} {layers}");
    }

    #[test]
    fn cut_ground_is_filled_as_one_piece_of_earth() {
        let mut doc = Document::new();
        let at = Point2::new;
        let ground = doc.transact("Ground", |t| {
            let level = t.create_level(None, 0.0)?;
            let corners = [(-5e3, -5e3), (5e3, -5e3), (5e3, 5e3), (-5e3, 5e3)];
            let edge = corners.map(|(x, y)| at(x, y)).to_vec();
            let heights = vec![
                (at(-1000.0, 300.0), 400.0),
                (at(1500.0, -700.0), -200.0),
                (at(3000.0, 2500.0), 900.0),
            ];
            t.create_terrain(level, edge, heights)
        });
        let model = BuildingModel::new(&doc);
        let plane = Plane::section(Line2::new(at(-6000.0, 0.0), at(6000.0, 0.0)));
        let found = cut_layers(&model, &plane);
        // However many triangles it is made of.
        let [(face, Some(coat))] = &found.faces[..] else {
            panic!("{:?}", found.faces);
        };
        assert_eq!((Ok(face.id), coat.hatch), (ground, Hatch::Earth));
        assert!(face.outline.len() > 6);
        let across = face.outline.iter().map(|(x, _)| *x);
        let (low, high) = across.fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)));
        assert!((low - 1000.0).abs() < 1e-3 && (high - 11000.0).abs() < 1e-3);
    }

    #[test]
    fn layers_lean_with_their_wall() {
        use paramaxis_core::{BuiltIn, Layer, LayerFunction, Value, WallStructure};
        let mut doc = building();
        let kind = doc.default_wall_type();
        let wall = doc.instances_of(kind)[0];
        doc.transact("Lean", |t| {
            let usual = t.add_usual_materials()?;
            let layer = |function, thickness, i: usize| Layer {
                material: Some(usual[i]),
                ..Layer::new(function, thickness)
            };
            let outer = layer(LayerFunction::Finish, 50.0, 0);
            let core = layer(LayerFunction::Structure, 150.0, 1);
            t.set_structure(kind, WallStructure::new(vec![outer], vec![core], vec![])?)?;
            t.set_parameter(wall, BuiltIn::Slant, Value::Angle(0.4))
        })
        .unwrap();
        let model = BuildingModel::new(&doc);
        assert!(model.walls()[&wall].is_leaning());
        let (a, b) = (Point2::new(-5000.0, 2000.0), Point2::new(4000.0, 2000.0));
        let plane = Plane::section(Line2::new(a, b));
        let found = cut_layers(&model, &plane);
        let area = |outline: &[(f64, f64)]| {
            let next = outline.iter().cycle().skip(1);
            let twice = outline.iter().zip(next);
            let twice: f64 = twice.map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum();
            twice.abs() / 2.0
        };
        let all = found.faces.iter().filter(|(f, _)| f.id == wall);
        let (mut areas, mut count) = ([0.0; 2], 0);
        let first = all.clone().next().unwrap().1;
        for (face, coat) in all {
            areas[usize::from(*coat != first)] += area(&face.outline);
            count += 1;
        }
        assert!((areas[0] - 50.0 * 3000.0).abs() < 1.0, "{areas:?}");
        assert!((areas[1] - 150.0 * 3000.0).abs() < 1.0, "{areas:?}");
        // One meets the other all the way up.
        let joints = found.joints.iter().filter(|(id, _)| *id == wall);
        assert_eq!(joints.clone().count() * 2, count);
        let up: f64 = joints.map(|(_, [a, b])| (a.1 - b.1).abs()).sum();
        assert!((up - 3000.0).abs() < 1.0);

        // A plan shows them where they are at the height of its cut.
        let level = doc.levels()[0];
        let walls = crate::walls_on(&doc, model.walls(), level, 1200.0).unwrap();
        let layers = crate::layer_shapes_on(&doc, model.walls(), &walls, level, 1200.0);
        let layers: Vec<_> = layers.iter().filter(|l| l.id == wall).collect();
        let whole = &model.walls()[&wall].outlines_at(1200.0)[0];
        let range = |points: &[Point2]| {
            let xs = points.iter().map(|p| p.x);
            xs.fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)))
        };
        let (low, high) = range(whole);
        let spans: Vec<_> = layers.iter().map(|l| range(&l.outlines[0])).collect();
        assert_eq!(spans.len(), 2);
        let least = spans.iter().map(|s| s.0).fold(f64::MAX, f64::min);
        let most = spans.iter().map(|s| s.1).fold(f64::MIN, f64::max);
        assert!((least - low).abs() < 1e-6 && (most - high).abs() < 1e-6);
        assert!((low + 100.0).abs() > 400.0, "well away from its foot");
    }

    #[test]
    fn parts_of_a_section_cut_in_different_places() {
        let doc = building();
        let model = BuildingModel::new(&doc);
        let at = Point2::new;
        let plane = Plane::section(Line2::new(at(-1000.0, 1000.0), at(6000.0, 1000.0)));
        let part = |from, to, beyond| SectionStep { from, to, beyond };
        let sight = Sight::along(paramaxis_core::DetailLevel::Coarse, plane.forward());
        let whole = cut_faces(&model, &plane, sight);
        let count = |steps: &[SectionStep]| stepped_faces(&model, &plane, steps, sight);
        assert_eq!(count(&[part(0.0, 7000.0, 0.0)]), whole);
        // The second part is clear of the building, so only the first cuts.
        let cut = count(&[part(0.0, 3000.0, 0.0), part(3000.0, 7000.0, 90_000.0)]);
        assert!(!cut.is_empty() && cut.len() < whole.len() + 1);
        let right = cut.iter().flat_map(|f| &f.outline).map(|p| p.0);
        assert!(right.fold(f64::MIN, f64::max) <= 3000.0);
        // Both parts in it, what they cut is next to each other.
        let cut = count(&[part(0.0, 3000.0, 0.0), part(3000.0, 7000.0, 50.0)]);
        let area = |faces: &[CutFace]| -> f64 {
            let wide = |f: &CutFace| {
                let next = f.outline.iter().cycle().skip(1);
                let pairs = f.outline.iter().zip(next);
                pairs.map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum::<f64>().abs() / 2.0
            };
            faces.iter().map(wide).sum()
        };
        assert!((area(&cut) - area(&whole)).abs() < 1.0);
        assert!(cut.iter().any(|f| f.beyond == 50.0));
    }
}
