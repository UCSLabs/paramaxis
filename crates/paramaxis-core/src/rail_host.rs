//! What railings go up and down with: a stair, a ramp, a floor, a roof or the
//! ground, whatever of it is under them.

use std::collections::BTreeSet;
use std::ops::Range;

use crate::document::wrong_kind;
use crate::model::Shape;
use crate::rails::{Stop, rails};
use crate::stair::{Frame, Stair, StairRules, run_risers};
use crate::{
    BuiltIn, Category, Document, ElementId, Line2, Point2, Prism, Result, SlabShape, Transaction,
    Value,
};

/// How closely a path is looked at for where what is under it changes.
const STEP: f64 = 50.0;
/// How far a rail may be from where it should be where the ground is uneven.
const CLOSE: f64 = 5.0;
/// A length of rail shorter than this is left out.
const SHORTEST: f64 = 60.0;

/// The top of something that a railing goes over.
enum Under<'a> {
    Stair(&'a Stair, StairRules, f64, f64),
    Slab(Box<SlabShape>),
    Ground(ElementId),
}

/// How far a point is from the middle of a run, beyond it or to its side.
fn away(frame: &Frame, p: Point2, width: f64) -> (f64, f64) {
    let (dx, dy) = frame.along;
    let (x, y) = (p.x - frame.line.start.x, p.y - frame.line.start.y);
    let (along, side) = (x * dx + y * dy, x * dy - y * dx);
    let beyond = (-along).max(along - frame.line.length()).max(0.0);
    (along, beyond.hypot((side.abs() - width / 2.0).max(0.0)))
}

impl Stair {
    /// The elevation that a rail goes over at a place: the line of its nosings,
    /// or a landing. Also how far from the stair the place is.
    fn walked(&self, rules: &StairRules, [base, height]: [f64; 2], p: Point2) -> (f64, f64) {
        if let Some(sweep) = self.sweep {
            let run = self.runs[0];
            let (radius, way) = (run.length(), |q: Point2| {
                (q.y - run.end.y).atan2(q.x - run.end.x)
            });
            let round = (way(p) - way(run.start)) * sweep.signum();
            // Just before its foot is not all the way round.
            let round = (round + 0.05).rem_euclid(std::f64::consts::TAU) - 0.05;
            let share = (round / sweep.abs()).clamp(0.0, 1.0);
            let rise = height / f64::from(run_risers(radius * sweep.abs(), rules));
            let off = (p.x - run.end.x).hypot(p.y - run.end.y) - radius;
            let off = (off.abs() - self.width / 2.0).max(0.0);
            return (base + rise + (height - rise) * share, off);
        }
        let climbs = self.climbs(rules, height);
        let frames: Vec<_> = self.runs.iter().map(|r| Frame::new(*r)).collect();
        let near = frames.iter().map(|f| away(f, p, self.width));
        let near: Vec<_> = near.collect();
        let (i, (along, off)) = near
            .iter()
            .copied()
            .enumerate()
            .min_by(|a, b| a.1.1.total_cmp(&b.1.1))
            .unwrap_or((0, (0.0, f64::MAX)));
        // On a landing it is level, or climbs on if there are steps there.
        for i in 0..frames.len() - 1 {
            if off > 0.0 && crate::is_inside(&self.landing_after(i), p) {
                let (from, to) = (near[i].1, near[i + 1].1);
                let share = from / (from + to).max(1e-9);
                let (low, high) = (climbs[i].1, climbs[i + 1].0);
                return (base + low + (high - low) * share, 0.0);
            }
        }
        let length = frames[i].line.length();
        let (from, to) = climbs[i];
        if along < 0.0 {
            return (base + from, off);
        }
        if along > length {
            return (base + to, off);
        }
        let lift = match rules.is_ramp() {
            true => 0.0,
            false => (to - from) / f64::from(run_risers(length, rules)),
        };
        (
            base + from + lift + (to - from - lift) * along / length,
            off,
        )
    }
}

impl Under<'_> {
    /// How high it is at a place, and how far from it that is. `None` if it has
    /// nothing to say of it.
    fn at(&self, doc: &Document, p: Point2) -> Option<(f64, f64)> {
        match self {
            Self::Stair(stair, rules, base, height) => {
                Some(stair.walked(rules, [*base, *height], p))
            }
            Self::Slab(slab) => {
                let off = || {
                    let edges = slab.loops.iter().flat_map(|l| crate::slab::edges(l));
                    let gaps = edges.map(|e| Line2::new(e.nearest(p), p).length());
                    gaps.fold(f64::MAX, f64::min)
                };
                if slab.faces.is_empty() {
                    return Some((slab.top, if slab.covers(p) { 0.0 } else { off() }));
                }
                if let Some(under) = slab.underside(p) {
                    return Some((under + slab.thickness, 0.0));
                }
                // Just past an edge, as high as at the edge.
                let edges = slab.faces.iter().flat_map(|f| {
                    let count = f.corners.len();
                    (0..count).map(move |i| {
                        let edge = Line2::new(f.corners[i].0, f.corners[(i + 1) % count].0);
                        (f, edge.nearest(p))
                    })
                });
                let gap = |q: &Point2| (q.x - p.x).hypot(q.y - p.y);
                let (face, at) = edges.min_by(|a, b| gap(&a.1).total_cmp(&gap(&b.1)))?;
                Some((slab.bottom + face.height_at(at) + slab.thickness, gap(&at)))
            }
            Self::Ground(id) => Some((doc.ground_at(*id, p)?, 0.0)),
        }
    }
}

/// The parts of a length over each of which a height changes evenly, and what
/// it is at both ends of each.
fn even(length: f64, height: impl Fn(f64) -> f64) -> Vec<(Range<f64>, [f64; 2])> {
    const NEXT: f64 = 0.5;
    let mut parts = vec![];
    let mut from = 0.0;
    while length - from > 1.0 {
        // Just past a change rather than on it.
        let (a, b) = (from + NEXT, (from + STEP / 2.0).min(length - NEXT));
        let (low, high) = (height(a), height(b));
        let slope = if b > a { (high - low) / (b - a) } else { 0.0 };
        let expected = |x: f64| low + slope * (x - a);
        let fits = |x: f64| (height(x) - expected(x)).abs() <= CLOSE;
        let mut to = b;
        let mut end = length;
        while to < length - NEXT {
            let next = (to + STEP).min(length - NEXT);
            if !fits(next) {
                let (mut good, mut bad) = (to, next);
                while bad - good > 0.1 {
                    let middle = (good + bad) / 2.0;
                    match fits(middle) {
                        true => good = middle,
                        false => bad = middle,
                    }
                }
                end = good;
                break;
            }
            to = next;
        }
        // Never stuck where it is.
        let end = end.max(from + 1.0).min(length);
        let last = height((end - NEXT).max(a));
        parts.push((from..end, [expected(from), last]));
        from = end;
    }
    parts
}

impl Document {
    /// `from` is the height of a railing over it, which says which storey of a
    /// stair it is on.
    fn under(&self, host: ElementId, from: f64) -> Option<Under<'_>> {
        Some(match &self.instance(host).ok()?.shape {
            Shape::Stair(stair) => {
                let rules = self.stair_rules(self.type_of(host).ok()?).ok()?;
                let flights = self.flights(host).ok()?;
                let below = flights.iter().rev().find(|f| f.0 <= from + 1.0);
                let (base, height) = *below.or(flights.first())?;
                Under::Stair(stair, rules, base, height)
            }
            Shape::Slab(_) if !self.is_overhead(host) => {
                Under::Slab(Box::new(self.uncut_slab(host).ok()?))
            }
            Shape::Site(_) if self.terrain_outline(host).is_some() => Under::Ground(host),
            _ => return None,
        })
    }

    fn is_overhead(&self, slab: ElementId) -> bool {
        let walked = [Category::Floors, Category::Roofs];
        !self.category(slab).is_ok_and(|c| walked.contains(&c))
    }

    /// What a railing goes up and down with, if not just its level.
    pub fn railing_host(&self, railing: ElementId) -> Result<Option<ElementId>> {
        Ok(self.railing(railing)?.host)
    }

    /// Railings that go up and down with something, and what with. Unlike what
    /// rests on others, they are moved and copied by themselves.
    pub(crate) fn railed(&self) -> impl Iterator<Item = (ElementId, ElementId)> {
        self.instances().filter_map(|(id, i)| match &i.shape {
            Shape::Railing(railing) => Some((id, railing.host?)),
            _ => None,
        })
    }

    /// What is under most of a path, that a railing along it could go up and
    /// down with. The likeliest is first: a stair before a floor, and that
    /// before the ground, and then the nearest to `level`.
    pub fn railing_hosts(&self, path: &[Point2], level: ElementId) -> Vec<ElementId> {
        let base = self.elevation(level).unwrap_or_default();
        let points: Vec<_> = path
            .windows(2)
            .flat_map(|w| {
                let line = Line2::new(w[0], w[1]);
                [0.1, 0.3, 0.5, 0.7, 0.9].map(|part| line.at(line.length() * part))
            })
            .collect();
        let mut found: Vec<_> = self
            .instances()
            .filter_map(|(id, _)| {
                let under = self.under(id, base)?;
                let near = points.iter().filter_map(|p| under.at(self, *p));
                // At the very edge counts, as that is where most railings go.
                let near: Vec<_> = near.filter(|(_, off)| *off <= 150.0).collect();
                if near.len() * 2 <= points.len() {
                    return None;
                }
                let kind = match under {
                    Under::Stair(..) => 0,
                    Under::Slab(_) => 1,
                    Under::Ground(_) => 2,
                };
                let gap = near.iter().map(|(z, _)| (z - base).abs());
                Some((kind, gap.fold(f64::MAX, f64::min), id))
            })
            .collect();
        found.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        found.into_iter().map(|(.., id)| id).collect()
    }

    /// The same for a railing that is there.
    pub fn hosts_under(&self, railing: ElementId) -> Vec<ElementId> {
        let Ok(railing) = self.railing(railing) else {
            return vec![];
        };
        self.railing_hosts(&railing.path, railing.level)
    }

    /// The rails and posts of a railing, of what its type says.
    pub(crate) fn railing_parts(&self, id: ElementId) -> Option<Vec<Prism>> {
        let mut parts = self.bare_railing_parts(id)?;
        let kind = self.type_record(self.type_of(id).ok()?).ok()?;
        let made = kind.values.get(&BuiltIn::RailMaterial.into());
        if let Some(Value::Material(Some(m))) = made
            && let Ok(material) = self.material(*m)
        {
            for part in parts.iter_mut().filter(|p| p.color != crate::Color::GLASS) {
                part.color = material.coat.color;
                part.texture = material.coat.texture;
            }
        }
        Some(parts)
    }

    /// What a type of railing is made of, if it says.
    pub(crate) fn rail_coat(&self, kind: ElementId) -> Option<crate::Coat> {
        let kind = self.type_record(kind).ok()?;
        match kind.values.get(&BuiltIn::RailMaterial.into()) {
            Some(Value::Material(Some(m))) => self.material(*m).ok().map(|m| m.coat),
            _ => None,
        }
    }

    /// What the frame of a curtain wall's type is made of, if it says.
    pub(crate) fn frame_coat(&self, wall: ElementId) -> Option<crate::Coat> {
        let kind = self.type_record(self.type_of(wall).ok()?).ok()?;
        let made = kind.values.get(&BuiltIn::FrameMaterial.into());
        match made {
            Some(Value::Material(Some(m))) => self.material(*m).ok().map(|m| m.coat),
            _ => None,
        }
    }

    fn bare_railing_parts(&self, id: ElementId) -> Option<Vec<Prism>> {
        let railing = self.railing(id).ok()?;
        let make = self.railing_make(self.type_of(id).ok()?);
        let base = self.elevation(id).ok()?;
        let Some(under) = railing.host.and_then(|host| self.under(host, base)) else {
            let stops: Vec<_> = railing.path.iter().map(|p| Stop::new(*p, base)).collect();
            return Some(rails(&stops, railing.height, make));
        };
        let mut parts = vec![];
        let mut stops: Vec<Stop> = vec![];
        for pair in railing.path.windows(2) {
            let line = Line2::new(pair[0], pair[1]);
            let height = |along: f64| match under.at(self, line.at(along)) {
                Some((z, _)) => z + railing.offset,
                None => base,
            };
            for (along, heights) in even(line.length(), height) {
                if along.end - along.start < SHORTEST {
                    parts.extend(rails(&std::mem::take(&mut stops), railing.height, make));
                    continue;
                }
                let [from, to] = [along.start, along.end].map(|x| line.at(x));
                let goes_on = stops.last().is_some_and(|last| {
                    let apart = Line2::new(last.at, from).length();
                    (last.z - heights[0]).abs() < CLOSE * 4.0 && apart < 1.0
                });
                if !goes_on {
                    parts.extend(rails(&std::mem::take(&mut stops), railing.height, make));
                    stops.push(Stop::new(from, heights[0]));
                }
                stops.push(Stop::new(to, heights[1]));
            }
        }
        parts.extend(rails(&stops, railing.height, make));
        Some(parts)
    }
}

impl Document {
    /// What a type of railing says of its posts and rails.
    pub fn railing_make(&self, type_id: ElementId) -> crate::rails::RailingMake {
        let usual = crate::rails::RailingMake::default();
        let Ok(kind) = self.type_record(type_id) else {
            return usual;
        };
        let get = |b: BuiltIn| {
            let value = kind.values.get(&b.into());
            value.filter(|v| crate::opening_build::check_make(b, v).is_ok())
        };
        let length = |b, usual| match get(b) {
            Some(Value::Length(v)) => *v,
            _ => usual,
        };
        crate::rails::RailingMake {
            apart: length(BuiltIn::PostSpacing, usual.apart),
            post: length(BuiltIn::PostWidth, usual.post),
            lower: match get(BuiltIn::LowerRails) {
                Some(Value::Integer(v)) => *v as u32,
                _ => usual.lower,
            },
            balusters: length(BuiltIn::BalusterSpacing, usual.balusters),
            glass: matches!(get(BuiltIn::GlassPanels), Some(Value::YesNo(true))),
        }
    }
}

impl Transaction<'_> {
    /// Has railings that went to another level without what was under them keep
    /// to that level.
    pub(crate) fn leave_hosts(&mut self, moved: &BTreeSet<ElementId>) -> Result<()> {
        for id in moved {
            let host = self.railing(*id).ok().and_then(|r| r.host);
            if host.is_some_and(|h| !moved.contains(&h)) {
                self.host_railing(*id, None)?;
            }
        }
        Ok(())
    }

    /// Has a railing go up and down with something, or keep to its level.
    pub fn host_railing(&mut self, railing: ElementId, on: Option<ElementId>) -> Result<()> {
        self.railing(railing)?;
        if let Some(on) = on
            && self.under(on, 0.0).is_none()
        {
            return Err(wrong_kind(on, "stair, ramp, floor, roof or ground"));
        }
        self.update_instance(railing, |i| {
            if let Shape::Railing(railing) = &mut i.shape {
                railing.host = on;
            }
        })
    }
}
