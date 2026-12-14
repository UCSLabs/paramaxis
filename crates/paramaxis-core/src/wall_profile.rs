//! Outlines of walls as seen from the side, where that is not a rectangle.

use serde::{Deserialize, Serialize};

use crate::model::Shape;
use crate::slab::flatten;
use crate::stair_landing::Sketched;
use crate::{Boundary, Document, ElementId, Error, Point2, Result, Transaction};

/// Corners nearer than this along a wall are at the same place.
const CLOSE: f64 = 0.05;
/// How far an outline can stop short of the ends of its wall.
const SHORT: f64 = 5.0;
const MIN_HEIGHT: f64 = 1.0;

/// What a wall is cut to. Places are along it from its start, and up from its
/// base.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct WallProfile {
    outline: Sketched,
    /// How high the wall was when it was drawn. What was at its top or above
    /// goes up and down with that.
    height: f64,
}

/// A part of a wall with the same slopes all along it, each as the height at
/// both ends.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Span {
    pub along: [f64; 2],
    pub foot: [f64; 2],
    pub top: [f64; 2],
}

fn invalid<T>(why: &str) -> Result<T> {
    Err(Error::InvalidValue(why.into()))
}

fn at(span: [f64; 2], height: [f64; 2], x: f64) -> f64 {
    let share = (x - span[0]) / (span[1] - span[0]);
    height[0] + (height[1] - height[0]) * share.clamp(0.0, 1.0)
}

impl WallProfile {
    fn lift(&self, height: f64, p: Point2) -> Point2 {
        match p.y >= self.height - MIN_HEIGHT {
            true => Point2::new(p.x, p.y + height - self.height),
            false => p,
        }
    }

    /// The stretches of wall from one end of the outline to the other, for a
    /// wall so high. None if it overhangs or has a gap in its middle.
    fn spans(&self, height: f64) -> Option<Vec<Span>> {
        let points = self.outline.flat();
        let mut places: Vec<f64> = points.iter().map(|p| p.x).collect();
        places.sort_by(f64::total_cmp);
        places.dedup_by(|b, a| *b - *a < CLOSE);
        let edges = || points.iter().zip(points.iter().cycle().skip(1));
        let mut spans = vec![];
        for pair in places.windows(2) {
            let along = [pair[0], pair[1]];
            let middle = (along[0] + along[1]) / 2.0;
            let through = edges().filter(|(a, b)| a.x.min(b.x) < middle && middle < a.x.max(b.x));
            let through = through.map(|(a, b)| {
                let (a, b) = if a.x < b.x { (a, b) } else { (b, a) };
                let drawn = at([a.x, b.x], [a.y, b.y], middle);
                let now = [a, b].map(|p| self.lift(height, *p).y);
                (drawn, along.map(|x| at([a.x, b.x], now, x)))
            });
            let mut through: Vec<_> = through.collect();
            // As it was drawn, however low the wall has become since.
            through.sort_by(|a, b| a.0.total_cmp(&b.0));
            let [(_, foot), (_, top)] = through[..] else {
                return None;
            };
            spans.push(Span { along, foot, top });
        }
        (!spans.is_empty()).then_some(spans)
    }

    /// The same for a wall so long, whatever length it was before. Where it
    /// now goes on further, it is as high as it was at that end.
    pub(crate) fn fitted(&self, length: f64, height: f64) -> Vec<Span> {
        let spans = self.spans(height).unwrap_or_default();
        let (Some(first), Some(last)) = (spans.first().copied(), spans.last().copied()) else {
            return vec![];
        };
        let level = |from: f64, to: f64, foot: f64, top: f64| Span {
            along: [from, to],
            foot: [foot; 2],
            top: [top; 2],
        };
        let before = level(f64::MIN, first.along[0], first.foot[0], first.top[0]);
        let after = level(last.along[1], f64::MAX, last.foot[1], last.top[1]);
        let all = std::iter::once(before).chain(spans).chain([after]);
        let kept = all.filter_map(|s| {
            let along = [s.along[0].max(0.0), s.along[1].min(length)];
            (along[1] - along[0] > CLOSE).then(|| Span {
                along,
                foot: along.map(|x| at(s.along, s.foot, x)),
                top: along.map(|x| at(s.along, s.top, x)),
            })
        });
        kept.collect()
    }

    /// Its foot and its top at a place along it.
    pub(crate) fn at(&self, along: f64, length: f64, height: f64) -> [f64; 2] {
        let spans = self.fitted(length, height);
        let span = spans.iter().find(|s| along <= s.along[1]);
        span.or(spans.last()).map_or([0.0, height], |s| {
            [at(s.along, s.foot, along), at(s.along, s.top, along)]
        })
    }

    /// What is left of the outline, without curves if any of it has gone.
    fn left(&self, length: f64, height: f64) -> Sketched {
        let lifted = Sketched {
            outline: self
                .outline
                .outline
                .iter()
                .map(|p| self.lift(height, *p))
                .collect(),
            ..self.outline.clone()
        };
        let spans = self.spans(height).unwrap_or_default();
        let is_whole = match (spans.first(), spans.last()) {
            (Some(a), Some(b)) => a.along[0].abs() < SHORT && (b.along[1] - length).abs() < SHORT,
            _ => true,
        };
        if is_whole {
            return lifted;
        }
        let spans = self.fitted(length, height);
        let feet = spans
            .iter()
            .flat_map(|s| [0, 1].map(|i| Point2::new(s.along[i], s.foot[i])));
        let back = spans.iter().rev();
        let tops = back.flat_map(|s| [1, 0].map(|i| Point2::new(s.along[i], s.top[i])));
        Sketched::new(0, tidy(feet.chain(tops).collect()), vec![])
    }

    /// Its wall starts further along than it did.
    pub(crate) fn shift(&mut self, by: f64) {
        self.outline.outline.iter_mut().for_each(|p| p.x -= by);
    }

    /// Its wall is so many times as long, and as high as before.
    pub(crate) fn stretch(&mut self, by: f64) {
        if !self.outline.bulges.is_empty() {
            let boundary = self.outline.boundary();
            let flat = flatten(&boundary.loops, &boundary.bulges).remove(0);
            self.outline = Sketched::new(0, flat, vec![]);
        }
        self.outline.outline.iter_mut().for_each(|p| p.x *= by);
    }
}

/// Without corners that are twice in the same place, or on a straight edge.
fn tidy(mut outline: Vec<Point2>) -> Vec<Point2> {
    let mut i = 0;
    while outline.len() > 3 && i < outline.len() {
        let count = outline.len();
        let (a, p, b) = (
            outline[(i + count - 1) % count],
            outline[i],
            outline[(i + 1) % count],
        );
        let (u, v) = ((p.x - a.x, p.y - a.y), (b.x - p.x, b.y - p.y));
        let [before, after] = [u, v].map(|(x, y)| x.hypot(y));
        let aside = (u.0 * v.1 - u.1 * v.0).abs();
        if before < CLOSE || aside <= 1e-6 * before * after && u.0 * v.0 + u.1 * v.1 > 0.0 {
            outline.remove(i);
            // The one before may be on a straight edge now.
            i = i.saturating_sub(1);
        } else {
            i += 1;
        }
    }
    outline
}

impl Document {
    /// Whether a wall can be cut to an outline: if it is straight and upright.
    pub fn can_shape_wall(&self, wall: ElementId) -> bool {
        self.wall(wall)
            .is_ok_and(|w| !w.line.is_arc() && w.slant == 0.0)
    }

    pub fn has_wall_profile(&self, wall: ElementId) -> bool {
        self.wall(wall).is_ok_and(|w| w.profile.is_some())
    }

    /// The outline of a wall as seen from its exterior or interior, whichever
    /// has its start on the left, with places along it and up from its base.
    /// What a roof does to its top is left out.
    pub fn wall_profile(&self, wall: ElementId) -> Result<Boundary> {
        let g = self.wall_geometry(wall)?;
        let (length, height) = (g.length(), g.height());
        Ok(match &self.wall(wall)?.profile {
            Some(profile) => profile.left(length, height).boundary(),
            None => {
                let corners = [(0.0, 0.0), (length, 0.0), (length, height), (0.0, height)];
                vec![corners.map(|(x, y)| Point2::new(x, y)).to_vec()].into()
            }
        })
    }

    pub(crate) fn check_wall_profile(&self, wall: ElementId) -> Result<()> {
        let Some(profile) = &self.wall(wall)?.profile else {
            return Ok(());
        };
        if !self.can_shape_wall(wall) {
            return invalid("only a wall that is straight and upright can have a profile");
        }
        profile.outline.boundary().check_edges()?;
        let g = self.wall_geometry(wall)?;
        if profile.spans(g.height()).is_none() {
            return invalid(
                "a profile cannot overhang or have a gap above another part of the wall; \
                 put an opening in it instead",
            );
        }
        let spans = profile.fitted(g.length(), g.height());
        let is_left = |s: &Span| (0..2).any(|i| s.top[i] - s.foot[i] >= MIN_HEIGHT);
        match spans.iter().any(is_left) {
            true => Ok(()),
            false => invalid("nothing would be left of the wall"),
        }
    }
}

impl Transaction<'_> {
    /// Cuts a wall to an outline, with places along it from its start and up
    /// from its base, or makes it a rectangle again.
    pub fn set_wall_profile(&mut self, wall: ElementId, to: Option<Boundary>) -> Result<()> {
        self.check_unpinned([&wall])?;
        let Some(to) = to else {
            return self.update_wall(wall, |w| w.profile = None);
        };
        to.check_edges()?;
        let [outline] = &to.loops[..] else {
            return invalid(
                "a profile is one outline; for a hole in the wall, put an opening in it",
            );
        };
        let bulges = to.bulges.first().cloned().unwrap_or_default();
        let g = self.wall_geometry(wall)?;
        let profile = WallProfile {
            outline: Sketched::new(0, outline.clone(), bulges),
            height: g.height(),
        };
        if let Some(spans) = profile.spans(g.height()) {
            let (from, to) = (spans[0].along[0], spans[spans.len() - 1].along[1]);
            if from.abs() > SHORT || (to - g.length()).abs() > SHORT {
                return invalid(
                    "a profile has to go from one end of the wall to the other; \
                     to make the wall longer or shorter, drag its ends",
                );
            }
        }
        self.update_wall(wall, |w| w.profile = Some(Box::new(profile)))
    }

    /// Changes the outline of a wall, if it has one.
    pub(crate) fn reprofile(
        &mut self,
        wall: ElementId,
        edit: impl FnOnce(&mut WallProfile),
    ) -> Result<()> {
        if self.wall(wall)?.profile.is_none() {
            return Ok(());
        }
        self.update_instance(wall, |i| {
            if let Shape::Wall(w) = &mut i.shape
                && let Some(profile) = &mut w.profile
            {
                edit(profile);
            }
        })
    }
}
