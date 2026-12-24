//! Where the ends of beams stop at the columns and beams that hold them.

use std::collections::{BTreeSet, HashMap};

use crate::structure::{Beam, Structural, member, upright};
use crate::{
    Color, ConnectionKind, Document, ElementId, Line2, Loop, Point2, Prism, Profile,
    StructuralType, Stuff,
};

/// Ends of beams this close to each other are at one joint.
const JOINT: f64 = 50.0;
/// The gap that steel is usually left to be put in place with.
pub(crate) const GAP: f64 = 10.0;
/// How wide the squares are that members are looked up by.
const CELL: f64 = 5000.0;
/// How far from parallel beams have to be for one to stop at the other, as the
/// sine of the angle.
const ACROSS: f64 = 0.25;

/// When something is there: the phase it is made in, the one it goes in, and
/// the design option it is part of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Life {
    created: Option<ElementId>,
    demolished: Option<ElementId>,
    option: Option<ElementId>,
}

impl Life {
    /// Whether this was made to fit the other.
    fn fits(self, other: Self) -> bool {
        (other.option.is_none() || other.option == self.option)
            && (other.demolished.is_none() || other.demolished == self.demolished)
            && (self.demolished.is_none() || other.created == self.created)
    }
}

#[derive(Debug, Clone)]
struct Support {
    id: ElementId,
    life: Life,
    /// Where it is in plan, without the hollows of its section.
    hull: Loop,
    prisms: Vec<Prism>,
    /// For a beam, and how deep it is.
    line: Option<(Line2, f64)>,
    /// Of its middle, at each end.
    heights: [f64; 2],
    bounds: [f64; 4],
}

/// All columns and beams, and which ends of beams have end plates.
#[derive(Debug, Clone, Default)]
pub(crate) struct Framing {
    supports: Vec<Support>,
    /// Those that are in each square of plan, or just outside it.
    cells: HashMap<(i64, i64), Vec<usize>>,
    plated: BTreeSet<(ElementId, usize)>,
}

/// A member to be held at its ends.
pub(crate) struct Held<'a> {
    pub id: ElementId,
    pub line: Line2,
    /// Of its middle, at each end.
    pub heights: [f64; 2],
    pub profile: &'a Profile,
    /// Whether it gives way to any other that ends where it does.
    pub is_minor: bool,
}

fn bounds(points: &[Point2]) -> [f64; 4] {
    let mut all = [f64::MAX, f64::MIN, f64::MAX, f64::MIN];
    for p in points {
        all = [
            all[0].min(p.x),
            all[1].max(p.x),
            all[2].min(p.y),
            all[3].max(p.y),
        ];
    }
    all
}

/// Whether a point is in an outline that goes round it without any hollows, or
/// within a millimetre.
fn is_in(hull: &Loop, p: Point2) -> bool {
    let sides = || crate::slab::edges(hull).map(|e| e.left_of(p));
    sides().all(|d| d > -1.0) || sides().all(|d| d < 1.0)
}

/// How far along a strip of so much to either side, from a point and in a
/// direction, an outline goes. `None` if it is not in the strip.
fn reach(outline: &[Point2], from: Point2, (dx, dy): (f64, f64), half: f64) -> Option<f64> {
    let half = half - 0.01;
    let place = |p: &Point2| {
        let (x, y) = (p.x - from.x, p.y - from.y);
        (x * dx + y * dy, y * dx - x * dy)
    };
    let mut far: Option<f64> = None;
    for (i, a) in outline.iter().enumerate() {
        let (a, b) = (place(a), place(&outline[(i + 1) % outline.len()]));
        let crossing = [-half, half].into_iter().filter_map(|side| {
            let (p, q) = (a.1 - side, b.1 - side);
            ((p > 0.0) != (q > 0.0)).then_some(a.0 + (b.0 - a.0) * p / (p - q))
        });
        let own = (a.1.abs() <= half).then_some(a.0);
        far = crossing.chain(own).chain(far).reduce(f64::max);
    }
    far
}

fn gap(a: Point2, b: Point2) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

impl Framing {
    pub fn new(doc: &Document) -> Self {
        let mut framing = Self::default();
        let color = Color { r: 0, g: 0, b: 0 };
        for (id, i) in doc.instances() {
            let crate::model::Shape::Structural(structural) = &i.shape else {
                continue;
            };
            let life = Life {
                created: i.created,
                demolished: i.demolished,
                option: i.option,
            };
            let support = match (structural, doc.structural_type(i.type_id)) {
                (Structural::Post(post), Some(StructuralType::Member { profile, .. })) => {
                    let Some(range) = doc.post_range(id, post) else {
                        continue;
                    };
                    let whole = match profile {
                        Profile::Round { .. } => profile,
                        _ => {
                            let (width, height) = profile.size();
                            Profile::Rectangle { width, height }
                        }
                    };
                    let (at, turn) = (post.position, post.rotation);
                    let mut hull = upright(&whole, at, turn, range, color);
                    let hull = std::mem::take(&mut hull[0].outline);
                    Support {
                        id,
                        life,
                        bounds: bounds(&hull),
                        hull,
                        prisms: upright(&profile, at, turn, range, color),
                        line: None,
                        heights: range,
                    }
                }
                (Structural::Beam(beam), Some(StructuralType::Member { profile, .. })) => {
                    let Some((line, heights)) = doc.whole_beam(beam, &profile) else {
                        continue;
                    };
                    let (points, total) = (line.points(), line.length());
                    let mut done = 0.0;
                    let mut prisms = vec![];
                    for w in points.windows(2) {
                        let part = Line2::new(w[0], w[1]);
                        let at = |d: f64| heights[0] + (heights[1] - heights[0]) * d / total;
                        let ends = [at(done), at(done + part.length())];
                        done += part.length();
                        prisms.extend(member(&profile, part, ends, color));
                    }
                    let all: Vec<_> = prisms.iter().flat_map(|p| p.outline.clone()).collect();
                    Support {
                        id,
                        life,
                        hull: vec![],
                        bounds: bounds(&all),
                        prisms,
                        line: Some((line, profile.size().1)),
                        heights,
                    }
                }
                (Structural::Connection(c), Some(StructuralType::Connection { kind, .. })) => {
                    if kind == ConnectionKind::EndPlate {
                        framing.plated.insert((c.member, c.end));
                    }
                    continue;
                }
                _ => continue,
            };
            let [left, right, front, back] = support.bounds;
            let cell = |v: f64| (v / CELL).floor() as i64;
            for x in cell(left - JOINT)..=cell(right + JOINT) {
                for y in cell(front - JOINT)..=cell(back + JOINT) {
                    let all = framing.cells.entry((x, y)).or_default();
                    all.push(framing.supports.len());
                }
            }
            framing.supports.push(support);
        }
        framing
    }

    /// What is at a place in plan, or nearly.
    fn by(&self, p: Point2) -> impl Iterator<Item = &Support> {
        let cell = ((p.x / CELL).floor() as i64, (p.y / CELL).floor() as i64);
        let all = self.cells.get(&cell).into_iter().flatten();
        all.map(|i| &self.supports[*i]).filter(move |s| s.is_by(p))
    }

    /// Whether a beam goes straight on from here as another.
    fn goes_on(&self, id: ElementId, at: Point2, (dx, dy): (f64, f64)) -> bool {
        let near = self.by(at).filter(|s| s.id != id);
        near.filter_map(|s| s.line).any(|(line, _)| {
            let ends = [(line.start, 0.0), (line.end, line.length())];
            ends.into_iter().any(|(end, along)| {
                let (x, y) = line.direction_at(along);
                gap(end, at) < JOINT && (x * dy - y * dx).abs() < ACROSS
            })
        })
    }

    /// How far back from where it ends a member has to stop, to be clear of
    /// what holds it there. `None` if nothing does.
    fn cut(&self, held: &Held<'_>, life: Life, end: usize) -> Option<f64> {
        let line = match end {
            0 => held.line,
            _ => held.line.reversed(),
        };
        let (at, along) = (line.start, line.direction_at(0.0));
        let (wide, deep) = held.profile.size();
        let z = held.heights[end];
        let mut near = vec![];
        for s in self.by(at) {
            if s.id == held.id || !life.fits(s.life) {
                continue;
            }
            let Some((other, depth)) = s.line else {
                let [low, high] = s.heights;
                if low - 1.0 <= z && z <= high + 1.0 && is_in(&s.hull, at) {
                    near.push((s, true));
                }
                continue;
            };
            let far = other.distance_along(at).clamp(0.0, other.length());
            let (x, y) = other.direction_at(far);
            if (x * along.1 - y * along.0).abs() < ACROSS {
                continue;
            }
            let height = s.heights[0] + (s.heights[1] - s.heights[0]) * far / other.length();
            let is_over = (height - z).abs() < (deep + depth) / 2.0 - 1.0;
            let half = s.half_width();
            if !is_over || gap(other.at(far), at) > half + 1.0 {
                continue;
            }
            let corner = [other.start, other.end]
                .into_iter()
                .any(|p| gap(p, at) < JOINT);
            // Of beams that end together, what goes straight on comes first, and
            // then whichever was drawn first.
            if corner && !held.is_minor {
                let own = (!self.goes_on(held.id, at, along), held.id);
                if own < (!self.goes_on(s.id, at, (x, y)), s.id) {
                    continue;
                }
            }
            near.push((s, !corner));
        }
        // A column holds all that end at it.
        let is_held = near.iter().any(|(s, _)| s.line.is_none());
        let near = near.into_iter().filter(|(_, through)| *through || !is_held);
        let cuts = near.map(|(s, _)| {
            let there = s.prisms.iter().filter(|p| {
                let base = p.outline[0];
                let up = (at.x - base.x) * p.tilt.0 + (at.y - base.y) * p.tilt.1;
                p.low + up < z + deep / 2.0 - 1.0 && p.high + up > z - deep / 2.0 + 1.0
            });
            let far = there.filter_map(|p| reach(&p.outline, at, along, wide / 2.0));
            far.fold(0.0, f64::max)
        });
        cuts.reduce(f64::max)
    }
}

impl Support {
    fn is_by(&self, p: Point2) -> bool {
        let [left, right, front, back] = self.bounds;
        let by = JOINT;
        left - by < p.x && p.x < right + by && front - by < p.y && p.y < back + by
    }

    /// For a beam.
    fn half_width(&self) -> f64 {
        let Some((line, _)) = self.line else {
            return 0.0;
        };
        let first = line.points();
        let first = Line2::new(first[0], first[1]);
        let count = self.prisms.len() / (line.points().len() - 1).max(1);
        let sides = self.prisms.iter().take(count).flat_map(|p| &p.outline);
        sides.map(|p| first.left_of(*p).abs()).fold(0.0, f64::max)
    }
}

impl Document {
    /// The columns and beams that there are, worked out once for each change.
    pub(crate) fn framing(&self) -> &Framing {
        self.framing
            .get_or_init(|| std::sync::Arc::new(Framing::new(self)))
    }

    /// The gap left at an end of a beam, between it and what holds it.
    pub(crate) fn cutback(&self, id: ElementId, beam: &Beam, stuff: Stuff, end: usize) -> f64 {
        beam.cutbacks[end].unwrap_or_else(|| {
            // An end plate is what fills it.
            let is_plated = self.framing().plated.contains(&(id, end));
            match stuff == Stuff::Steel && !is_plated {
                true => GAP,
                false => 0.0,
            }
        })
    }

    /// How far to shorten a member at each end, with such gaps. `None` where
    /// nothing holds it, or its length there is set by hand.
    pub(crate) fn cuts(&self, held: &Held<'_>, gaps: [Option<f64>; 2]) -> [Option<f64>; 2] {
        let Ok(i) = self.instance(held.id) else {
            return [None; 2];
        };
        let life = Life {
            created: i.created,
            demolished: i.demolished,
            option: i.option,
        };
        if held.line.is_arc() {
            return [None; 2];
        }
        let framing = self.framing();
        let cuts = [0, 1].map(|end| Some(framing.cut(held, life, end)? + gaps[end]?));
        // It has to be there at all.
        let left = held.line.length() - cuts.iter().flatten().sum::<f64>();
        match left < 10.0 {
            true => [None; 2],
            false => cuts,
        }
    }
}
