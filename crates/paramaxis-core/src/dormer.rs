//! Roofs that stop where they go into another, and dormers made of them.

use std::collections::BTreeSet;

use crate::cut::{is_around, less, union};
use crate::model::{Record, Shape};
use crate::slab::signed_area;
use crate::{
    Category, ElementId, Error, Loop, Point2, Result, RoofFace, SlabShape, Through, Transaction,
};

/// A flat part of the top or the underside of a slab.
struct Plane {
    outline: Vec<Loop>,
    origin: Point2,
    height: f64,
    /// How fast it rises along each axis.
    rise: (f64, f64),
}

/// The parts of a slab's underside, or of what is so far above that.
fn planes(slab: &SlabShape, up: f64) -> Vec<Plane> {
    if slab.faces.is_empty() {
        return vec![Plane {
            outline: slab.loops.clone(),
            origin: Point2::new(0.0, 0.0),
            height: slab.bottom + up,
            rise: (0.0, 0.0),
        }];
    }
    let faces = slab.faces.iter().map(|face| {
        let (x, y) = face.edge.direction_at(0.0);
        let origin = face.corners[0].0;
        Plane {
            outline: vec![face.outline()],
            origin,
            height: slab.bottom + up + face.height_at(origin),
            rise: (-y * face.pitch, x * face.pitch),
        }
    });
    faces.collect()
}

impl Plane {
    fn height_at(&self, p: Point2) -> f64 {
        let (x, y) = (p.x - self.origin.x, p.y - self.origin.y);
        self.height + self.rise.0 * x + self.rise.1 * y
    }

    /// The parts of an outline where this is lower than another.
    fn lower_than(&self, other: &Self, outline: Loop) -> Vec<Loop> {
        let gap = |p: Point2| self.height_at(p) - other.height_at(p);
        let (lowest, highest) = outline.iter().fold((f64::MAX, f64::MIN), |(a, b), p| {
            (a.min(gap(*p)), b.max(gap(*p)))
        });
        if lowest > -0.1 {
            return vec![];
        }
        if highest < 0.1 {
            return vec![outline];
        }
        // Where they meet is a line, and the side of it to keep is as good as endless.
        let (x, y) = (self.rise.0 - other.rise.0, self.rise.1 - other.rise.1);
        let steep = x.hypot(y);
        let (x, y) = (x / steep, y / steep);
        let start = outline[0];
        let by = gap(start) / steep;
        let on = Point2::new(start.x - x * by, start.y - y * by);
        let far = outline.iter().map(|p| (p.x - on.x).hypot(p.y - on.y));
        let far = far.fold(0.0, f64::max) + 10.0;
        let at = |along: f64, down: f64| {
            Point2::new(on.x - y * along - x * down, on.y + x * along - y * down)
        };
        let half = vec![at(-far, 0.0), at(far, 0.0), at(far, far), at(-far, far)];
        crate::cut::pieces(&[outline], &[half], true)
    }
}

/// Where the underside of one slab is under that of another, or the same for
/// what is so far above each.
fn buried(slab: &SlabShape, other: &SlabShape, up: [f64; 2]) -> Vec<Loop> {
    let others = planes(other, up[1]);
    let mut parts = vec![];
    for own in planes(slab, up[0]) {
        for other in &others {
            let shared = crate::cut::pieces(&own.outline, &other.outline, true);
            parts.extend(shared.into_iter().flat_map(|l| own.lower_than(other, l)));
        }
    }
    union(&parts)
}

/// An outline without corners in the same place or spikes as thin as a hair,
/// which are left where edges that should be in line were rounded.
fn tidy(mut outline: Loop) -> Option<Loop> {
    let needless = |a: Point2, p: Point2, b: Point2| {
        let (x, y) = (p.x - a.x, p.y - a.y);
        let (u, v) = (b.x - p.x, b.y - p.y);
        let (here, next) = (x.hypot(y), u.hypot(v));
        let off = (x * v - y * u).abs() / here.max(next).max(1e-9);
        here < 1.0 || (off < 0.1 && x * u + y * v < 0.0)
    };
    let mut i = 0;
    while i < outline.len() && outline.len() >= 3 {
        let count = outline.len();
        let [a, p, b] = [i + count - 1, i, i + 1].map(|j| outline[j % count]);
        if needless(a, p, b) {
            outline.remove(i);
            // What is either side of it now has new neighbours.
            i = 0;
        } else {
            i += 1;
        }
    }
    (outline.len() >= 3).then_some(outline)
}

fn size(shape: &[Loop]) -> f64 {
    let holes: f64 = shape[1..].iter().map(|l| signed_area(l).abs()).sum();
    signed_area(&shape[0]).abs() - holes
}

impl SlabShape {
    /// Takes away what is inside or under another roof, and anything that comes
    /// out again beyond that: only the largest part left is kept.
    pub(crate) fn stop_at(&mut self, main: &Self) {
        let hidden = buried(self, main, [self.thickness, main.thickness]);
        if hidden.is_empty() {
            return;
        }
        let shapes = less(&self.loops, &hidden).into_iter();
        // A roof that is all inside another is left for someone to see.
        let Some(kept) = shapes.max_by(|a, b| size(a).total_cmp(&size(b))) else {
            return;
        };
        let kept: Vec<Loop> = kept.into_iter().filter_map(tidy).collect();
        if kept.is_empty() {
            return;
        }
        let faces = std::mem::take(&mut self.faces).into_iter();
        self.faces = faces
            .flat_map(|face| {
                let parts = crate::cut::pieces(&[face.outline()], &kept, true);
                let parts = parts.into_iter().filter_map(tidy).map(move |outline| {
                    let leans = match face.leans.is_empty() {
                        true => vec![],
                        false => outline
                            .iter()
                            .map(|p| crate::cut::lean_at(&face, *p))
                            .collect(),
                    };
                    let corners = outline.into_iter().map(|p| (p, face.height_at(p)));
                    RoofFace {
                        leans,
                        corners: corners.collect(),
                        ..face.clone()
                    }
                });
                parts.collect::<Vec<_>>()
            })
            .collect();
        self.loops = kept;
    }
}

/// Thin strips over the edges of an outline. Two that should touch are rounded
/// apart now and then, and what they shut in would be open through the gap.
fn seams(outline: &Loop) -> impl Iterator<Item = Loop> {
    const HALF: f64 = 0.05;
    let edges = crate::slab::edges(outline).filter(|e| e.length() > HALF);
    edges.map(|edge| {
        let (x, y) = edge.direction_at(0.0);
        let beside = |p: Point2, by: f64| Point2::new(p.x - y * by, p.y + x * by);
        let (a, b) = (edge.start, edge.end);
        vec![
            beside(a, -HALF),
            beside(b, -HALF),
            beside(b, HALF),
            beside(a, HALF),
        ]
    })
}

/// The space inside the walls of a dormer, up to where the undersides of the
/// two roofs meet.
fn inside(under: &SlabShape, over: &SlabShape, walls: impl Iterator<Item = Loop>) -> Option<Loop> {
    let mut solid = buried(over, under, [0.0; 2]);
    let seams: Vec<_> = solid.iter().flat_map(seams).collect();
    solid.extend(seams);
    solid.extend(walls);
    let spaces = less(&over.loops, &union(&solid)).into_iter();
    // What is not shut in runs to the edge of the small roof.
    let is_shut = |space: &Vec<Loop>| {
        let mut sides = crate::slab::edges(&space[0]);
        !sides.any(|e| is_around(&over.loops, e.at(e.length() / 2.0)))
    };
    let largest = spaces
        .filter(is_shut)
        .max_by(|a, b| size(a).total_cmp(&size(b)))?;
    largest.into_iter().next().and_then(tidy)
}

/// Whether outlines have the same corners, as near as makes no difference.
fn is_same(a: &[Loop], b: &[Loop]) -> bool {
    let is_near = |(p, q): (&Point2, &Point2)| (p.x - q.x).hypot(p.y - q.y) < 0.01;
    let is_same = |(a, b): (&Loop, &Loop)| a.len() == b.len() && a.iter().zip(b).all(is_near);
    a.len() == b.len() && a.iter().zip(b).all(is_same)
}

impl Transaction<'_> {
    /// Makes a roof stop where it goes into another, or go on as it was drawn.
    pub fn join_roof(&mut self, roof: ElementId, to: Option<ElementId>) -> Result<()> {
        let invalid = |why: &str| Err(Error::InvalidValue(why.into()));
        for id in to.into_iter().chain([roof]) {
            if self.slab(id).is_err() || self.category(id)? != Category::Roofs {
                return invalid("only a roof can stop at another roof");
            }
        }
        if to == Some(roof) {
            return invalid("a roof cannot stop at itself");
        }
        if let Some(to) = to
            && self.slab(to)?.joined == Some(roof)
        {
            return invalid("that roof already stops at this one");
        }
        self.update_slab(roof, |s| s.joined = to)
    }

    /// Makes a small roof and the walls under it into a dormer on a main roof.
    /// The small one stops at the main one, the walls go from one to the other,
    /// and the main roof is opened up inside them. Returns that opening.
    pub fn create_dormer(&mut self, main: ElementId, small: ElementId) -> Result<ElementId> {
        let invalid = |why: &str| Err(Error::InvalidValue(why.into()));
        self.join_roof(small, Some(main))?;
        let (under, over) = (self.uncut_slab(main)?, self.uncut_slab(small)?);
        let mut walls = vec![];
        for (id, shape) in self.wall_shapes() {
            let wall = self.wall(id)?;
            let free = |to: Option<ElementId>, own| to.is_none_or(|to| to == own);
            if !free(wall.attached, small) || !free(wall.standing, main) {
                continue;
            }
            let line = shape.geometry.centerline;
            let at = |part: f64| line.at(line.length() * part);
            let comes_out = [0.02, 0.25, 0.5, 0.75, 0.98].iter().any(|part| {
                let roof = under.underside(at(*part));
                roof.is_some_and(|z| z + under.thickness < shape.geometry.top_elevation)
            });
            if over.covers(at(0.5)) && comes_out {
                walls.push((id, shape.outline()));
            }
        }
        if walls.is_empty() {
            return invalid(
                "there are no walls under the small roof that come out through the main one",
            );
        }
        for (wall, _) in &walls {
            self.attach_top(*wall, Some(small))?;
            self.attach_base(*wall, Some(main))?;
        }
        let outlines = walls.into_iter().map(|(_, outline)| outline);
        let Some(outline) = inside(&under, &over, outlines) else {
            return invalid(
                "the walls and the small roof have to shut in a space, \
                 so both must go back into the main roof",
            );
        };
        let through = Through {
            host: main,
            is_square: false,
        };
        let made = self.dormer_openings().into_iter();
        for (opening, host, its_roof) in made {
            // Made again, it is still one opening.
            if (host, its_roof) == (main, small) {
                self.set_shaft_boundary(opening, vec![outline])?;
                self.set_dormer(opening, Some(small))?;
                return Ok(opening);
            }
        }
        let opening = self.create_opening_through(through, vec![outline])?;
        self.set_dormer(opening, Some(small))?;
        Ok(opening)
    }

    pub(crate) fn set_dormer(&mut self, opening: ElementId, to: Option<ElementId>) -> Result<()> {
        self.update_instance(opening, |i| {
            if let Shape::Shaft(shaft) = &mut i.shape {
                shaft.dormer = to;
            }
        })
    }

    /// Each opening that follows a dormer, with the main roof and the small one.
    fn dormer_openings(&self) -> Vec<(ElementId, ElementId, ElementId)> {
        let all = self.instances().filter_map(|(id, i)| match &i.shape {
            Shape::Shaft(shaft) if !i.pinned => Some((id, shaft.through?.host, shaft.dormer?)),
            _ => None,
        });
        all.collect()
    }

    /// Has openings that were moved by themselves no longer follow their dormer.
    pub(crate) fn leave_dormers(&mut self, moved: &BTreeSet<ElementId>) -> Result<()> {
        for (opening, main, small) in self.dormer_openings() {
            if moved.contains(&opening) && !moved.contains(&main) && !moved.contains(&small) {
                self.set_dormer(opening, None)?;
            }
        }
        Ok(())
    }

    /// Keeps the openings of dormers inside their walls, if any walls or roofs
    /// have changed. One stays as it is while they shut nothing in.
    pub(crate) fn settle_dormers(&mut self) -> Result<()> {
        let has_changed = self.touched().any(|(id, before)| {
            let is_one = |record: &Record| match record {
                Record::Instance(i) => {
                    matches!(i.shape, Shape::Wall(_) | Shape::Slab(_) | Shape::Level(_))
                }
                Record::Type(_) => true,
                _ => false,
            };
            before.is_some_and(is_one) || self.record(id).is_ok_and(is_one)
        });
        if !has_changed {
            return Ok(());
        }
        for (opening, main, small) in self.dormer_openings() {
            let Some(outline) = self.dormer_inside(main, small) else {
                continue;
            };
            let Some(through) = self.opening_through(opening) else {
                continue;
            };
            let loops = vec![outline];
            let old = &self.shaft(opening)?.loops;
            if is_same(old, &loops) || self.check_through(through, &loops, &[]).is_err() {
                continue;
            }
            self.set_shaft_boundary(opening, loops)?;
            self.set_dormer(opening, Some(small))?;
        }
        Ok(())
    }

    /// What the walls between two roofs shut in, if those still make a dormer.
    fn dormer_inside(&self, main: ElementId, small: ElementId) -> Option<Loop> {
        if self.slab(small).ok()?.joined != Some(main) {
            return None;
        }
        let (under, over) = (self.uncut_slab(main).ok()?, self.uncut_slab(small).ok()?);
        let walls = self.walls().filter(|id| {
            let wall = self.wall(*id);
            wall.is_ok_and(|w| (w.attached, w.standing) == (Some(small), Some(main)))
        });
        let outlines = walls.filter_map(|id| Some(self.wall_shape(id).ok()?.outline()));
        inside(&under, &over, outlines)
    }
}
