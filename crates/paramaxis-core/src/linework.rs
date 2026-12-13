//! Edges of what is built that one view draws in a way of its own.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{
    BuildingModel, Document, EdgeLine, ElementId, Error, Graphics, Line2, Point2, Result, Side,
    Transaction, Upright, model::Record,
};

/// A place in the model, in millimetres.
pub type Place = [f64; 3];

/// How far apart lines can be and still count as one, in millimetres.
const SAME: f64 = 1.0;
/// The most that an edge turns from one straight part of it to the next, as
/// the cosine of that. A curve is drawn as many of them.
const TURN: f64 = 0.9;

/// A view that draws edges in its own way. Upright ones go by their side, as
/// [`Upright::on`] does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeView {
    Plan(ElementId),
    Upright(Option<Side>),
}

/// Part of an edge, as a view keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ViewEdge {
    of: ElementId,
    /// Measured from the element, so that they move with it.
    ends: [Place; 2],
    line: EdgeLine,
}

/// Part of an edge, where it is now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Relined {
    pub ends: [Place; 2],
    /// `None` if it is not drawn.
    pub graphics: Option<Graphics>,
    pub line: EdgeLine,
}

pub(crate) fn forget(edges: &mut Vec<ViewEdge>, gone: impl Fn(&ElementId) -> bool) {
    let style = |line| matches!(line, EdgeLine::Style(id) if gone(&id));
    edges.retain(|e| !gone(&e.of) && !style(e.line));
}

fn less(a: Place, b: Place) -> Place {
    std::array::from_fn(|i| a[i] - b[i])
}

fn dot(a: Place, b: Place) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

fn length(a: Place) -> f64 {
    dot(a, a).sqrt()
}

/// The shares of the way along a line between which another lies on it.
fn shared([a, b]: [Place; 2], other: [Place; 2]) -> Option<(f64, f64)> {
    let way = less(b, a);
    let long = length(way);
    if long < 1e-6 {
        return None;
    }
    let shares = other.map(|p| dot(less(p, a), way) / (long * long));
    let off = |i: usize| {
        let on: Place = std::array::from_fn(|k| a[k] + way[k] * shares[i]);
        length(less(other[i], on))
    };
    if off(0) > SAME || off(1) > SAME {
        return None;
    }
    let [from, to] = [shares[0].min(shares[1]), shares[0].max(shares[1])];
    let (from, to) = (from.max(0.0), to.min(1.0));
    ((to - from) * long > SAME / 2.0).then_some((from, to))
}

/// A line through some points, divided where the way that it is drawn changes.
/// Of two that lie on the same part of it, the later counts.
pub fn divide<'a>(
    edges: &'a [Relined],
    points: &[Place],
) -> Vec<(Option<&'a Relined>, Vec<Place>)> {
    let mut runs: Vec<(Option<&Relined>, Vec<Place>)> = vec![];
    for pair in points.windows(2) {
        let ends = [pair[0], pair[1]];
        let on: Vec<_> = edges
            .iter()
            .filter_map(|e| Some((e, shared(ends, e.ends)?)))
            .collect();
        let mut stops = vec![0.0, 1.0];
        stops.extend(on.iter().flat_map(|(_, (a, b))| [*a, *b]));
        stops.sort_by(f64::total_cmp);
        stops.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        let at = |share: f64| match share {
            1.0 => ends[1],
            _ => std::array::from_fn(|k| ends[0][k] + (ends[1][k] - ends[0][k]) * share),
        };
        for part in stops.windows(2) {
            let middle = (part[0] + part[1]) / 2.0;
            let mut over = on.iter().rev();
            let edge = over
                .find(|(_, (a, b))| (*a..=*b).contains(&middle))
                .map(|(e, _)| *e);
            match runs.last_mut() {
                Some((last, run)) if last.map(|e| e.line) == edge.map(|e| e.line) => {
                    run.push(at(part[1]));
                }
                _ => runs.push((edge, vec![at(part[0]), at(part[1])])),
            }
        }
    }
    runs
}

/// The whole of an edge that is drawn as many lines, given one of them. It goes
/// on for as long as it hardly turns.
pub fn whole_edge(lines: &[[Place; 2]], from: usize) -> Vec<[Place; 2]> {
    let mut left: Vec<_> = lines.to_vec();
    let first = left.swap_remove(from);
    let mut found = vec![first];
    for ends in [first, [first[1], first[0]]] {
        let [mut back, mut tip] = ends;
        loop {
            let way = less(tip, back);
            let next = left.iter().enumerate().filter_map(|(i, &[a, b])| {
                let (near, far) = match length(less(a, tip)) <= SAME {
                    true => (a, b),
                    false if length(less(b, tip)) <= SAME => (b, a),
                    false => return None,
                };
                let on = less(far, near);
                let turn = dot(way, on) / (length(way) * length(on)).max(1e-9);
                (turn > TURN).then_some((turn, i, far))
            });
            let Some((_, i, far)) = next.max_by(|a, b| a.0.total_cmp(&b.0)) else {
                break;
            };
            found.push(left.swap_remove(i));
            (back, tip) = (tip, far);
        }
    }
    found
}

/// Where an element is and which way it runs.
#[derive(Clone, Copy)]
struct Frame {
    origin: Place,
    along: (f64, f64),
    /// 1 or -1, for which side of that is its front.
    side: f64,
}

impl Frame {
    /// That of the model, for what has none of its own.
    const MODEL: Self = Self {
        origin: [0.0; 3],
        along: (1.0, 0.0),
        side: 1.0,
    };

    fn new(line: Line2, elevation: f64, front: f64) -> Option<Self> {
        (line.length() > 1e-6).then(|| Self {
            origin: [line.start.x, line.start.y, elevation],
            along: Line2::new(line.start, line.end).direction_at(0.0),
            side: if front < 0.0 { -1.0 } else { 1.0 },
        })
    }

    /// Goes by the first side of an outline, with its inside in front.
    fn around(outline: &[Point2], elevation: f64) -> Option<Self> {
        let next = outline.iter().cycle().skip(1);
        let twice = outline.iter().zip(next).map(|(a, b)| a.x * b.y - b.x * a.y);
        let twice = twice.sum();
        let &[a, b, ..] = outline else {
            return None;
        };
        Self::new(Line2::new(a, b), elevation, twice)
    }

    fn of(model: &BuildingModel, id: ElementId) -> Self {
        let wall = |wall: &crate::WallShape| {
            let g = &wall.geometry;
            let line = Line2::new(g.location_line.start, g.location_line.end);
            let front = line.left_of(g.exterior_face.start) - line.left_of(g.interior_face.start);
            (line, g.base_elevation, front)
        };
        let found = if let Some(shape) = model.walls().get(&id) {
            let (line, base, front) = wall(shape);
            Self::new(line, base, front)
        } else if let Some(slab) = model.slabs().get(&id) {
            slab.loops
                .first()
                .and_then(|l| Self::around(l, slab.bottom))
        } else if let Some(built) = model.components().get(&id) {
            let first = built.prisms.first();
            first.and_then(|p| Self::around(&p.outline, p.low))
        } else {
            let mut openings = model
                .walls()
                .values()
                .flat_map(|w| w.openings().iter().map(move |o| (w, o)));
            openings.find(|(_, o)| o.id == id).and_then(|(host, o)| {
                let line = host.geometry.centerline;
                let ends = Line2::new(line.at(o.from), line.at(o.to));
                Self::new(ends, o.bottom, wall(host).2)
            })
        };
        found.unwrap_or(Self::MODEL)
    }

    fn inwards(&self, p: Place) -> Place {
        let [x, y, z] = less(p, self.origin);
        let (ax, ay) = self.along;
        [x * ax + y * ay, (y * ax - x * ay) * self.side, z]
    }

    fn outwards(&self, [along, across, up]: Place) -> Place {
        let across = across * self.side;
        let (ax, ay) = self.along;
        let [x, y, z] = self.origin;
        [
            x + along * ax - across * ay,
            y + along * ay + across * ax,
            z + up,
        ]
    }
}

impl Document {
    fn edges_kept(&self, view: EdgeView) -> Result<Vec<ViewEdge>> {
        Ok(match view {
            EdgeView::Plan(id) => self.view(id)?.linework.clone(),
            EdgeView::Upright(side) => self.upright(side).linework,
        })
    }

    /// The edges that a view draws in its own way. Those on a plan have no
    /// height.
    pub fn view_edges(
        &self,
        view: EdgeView,
        model: &BuildingModel,
    ) -> BTreeMap<ElementId, Vec<Relined>> {
        let mut found: BTreeMap<_, Vec<_>> = BTreeMap::new();
        let mut frames = BTreeMap::new();
        for edge in self.edges_kept(view).unwrap_or_default() {
            let frame = *frames
                .entry(edge.of)
                .or_insert_with(|| Frame::of(model, edge.of));
            let graphics = match edge.line {
                EdgeLine::Style(id) => Some(self.line_style(id).unwrap_or_default()),
                _ => None,
            };
            let ends = edge.ends.map(|p| frame.outwards(p));
            let ends = ends.map(|[x, y, z]| match view {
                EdgeView::Plan(_) => [x, y, 0.0],
                EdgeView::Upright(_) => [x, y, z],
            });
            found.entry(edge.of).or_default().push(Relined {
                ends,
                graphics,
                line: edge.line,
            });
        }
        found
    }

    pub(crate) fn check_view_edges(&self, edges: &[ViewEdge]) -> Result<()> {
        for edge in edges {
            self.instance(edge.of)?;
            if !edge.ends.iter().flatten().all(|v| v.is_finite()) {
                return Err(Error::InvalidValue("an edge must be somewhere".into()));
            }
            match edge.line {
                EdgeLine::Usual => {
                    let why = "an edge drawn as usual needs no line of its own";
                    return Err(Error::InvalidValue(why.into()));
                }
                EdgeLine::Invisible => {}
                EdgeLine::Style(id) => drop(self.line_style(id)?),
            }
        }
        Ok(())
    }

    /// How many edges that views draw in their own way are in a line style.
    pub(crate) fn view_edges_in(&self, style: ElementId) -> usize {
        let of = |edges: &[ViewEdge]| {
            let used = edges.iter().filter(|e| e.line == EdgeLine::Style(style));
            used.count()
        };
        let all = self.others().map(|(_, r)| match r {
            Record::View(view) => of(&view.linework),
            Record::Upright(upright) => of(&upright.linework),
            _ => 0,
        });
        all.sum()
    }
}

impl Transaction<'_> {
    /// Draws some edges of an element in a style in one view, or leaves them
    /// out of it, or draws them as usual again. `model` is as the view has it.
    pub fn set_view_edges(
        &mut self,
        view: EdgeView,
        model: &BuildingModel,
        of: ElementId,
        edges: &[[Place; 2]],
        line: EdgeLine,
    ) -> Result<()> {
        let frame = Frame::of(model, of);
        let place = |p: Place| match view {
            EdgeView::Plan(_) => [p[0], p[1], frame.origin[2]],
            EdgeView::Upright(_) => p,
        };
        let new: Vec<_> = edges
            .iter()
            .map(|ends| Relined {
                ends: ends.map(|p| frame.inwards(place(p))),
                graphics: None,
                line,
            })
            .collect();
        let mut kept = vec![];
        for edge in self.edges_kept(view)? {
            if edge.of != of {
                kept.push(edge);
                continue;
            }
            let parts = divide(&new, &edge.ends).into_iter();
            let spared = parts.filter(|(over, _)| over.is_none());
            kept.extend(spared.map(|(_, run)| ViewEdge {
                ends: [run[0], run[run.len() - 1]],
                ..edge
            }));
        }
        if line != EdgeLine::Usual {
            kept.extend(new.iter().map(|e| ViewEdge {
                of,
                ends: e.ends,
                line,
            }));
        }
        self.check_view_edges(&kept)?;
        match view {
            EdgeView::Plan(id) => {
                let mut record = self.view(id)?.clone();
                record.linework = kept;
                self.write(id, Some(Record::View(record)));
            }
            EdgeView::Upright(side) => self.update_upright(side, |u: &mut Upright| {
                u.linework = kept;
            })?,
        }
        Ok(())
    }
}
