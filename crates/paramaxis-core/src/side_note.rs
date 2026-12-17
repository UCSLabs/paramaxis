//! Dimensions and tags on elevations and sections. Like those on plans, they
//! are about things in the model and say what is true of them now.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::annotation::string_of;
use crate::model::Shape;
use crate::{
    Annotation, BuildingModel, Category, DimensionShape, Document, Draft, ElementId, Enclosure,
    Facing, Line2, Point2, Side, Value,
};

/// Something to measure to on an elevation or a section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SideReference {
    pub element: ElementId,
    pub edge: Edge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Edge {
    /// The sides of something built, as far as it goes, as they are seen when
    /// looking the way that a view was when it was measured.
    Left,
    Right,
    Bottom,
    Top,
    /// All there is of a level, a grid or a reference plane, or the middle of a
    /// wall that is seen end on.
    Line,
}

/// How a view sees plans: where across it starts, and which way is right.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Look {
    origin: Point2,
    right: (f64, f64),
}

impl Look {
    pub(crate) fn across(&self, p: Point2) -> f64 {
        (p.x - self.origin.x) * self.right.0 + (p.y - self.origin.y) * self.right.1
    }

    fn is_end_on(&self, line: Line2) -> bool {
        let (x, y) = line.direction_at(0.0);
        !line.is_arc() && (x * self.right.0 + y * self.right.1).abs() < 1e-4
    }
}

/// Opposite corners: the lowest to the left, and the highest to the right.
type SeenBox = [Point2; 2];

/// A part of a room less wide than this is not worth a name.
const NARROWEST: f64 = 100.0;

/// The parts of a line that are within a space, with the line moved so far
/// beyond where it is.
fn spans(space: &Enclosure, line: Line2, beyond: f64) -> Vec<[f64; 2]> {
    let loops = std::iter::once(&space.outline).chain(&space.islands);
    let mut crossings = vec![];
    for points in loops {
        let places: Vec<_> = points
            .iter()
            .map(|p| crate::section::measure(line, *p))
            .collect();
        for (i, (x, y)) in places.iter().enumerate() {
            let (u, v) = places[(i + 1) % places.len()];
            let (y, v) = (y - beyond, v - beyond);
            if (y < 0.0) != (v < 0.0) {
                crossings.push(x + (u - x) * y / (y - v));
            }
        }
    }
    crossings.sort_by(f64::total_cmp);
    crossings.as_chunks::<2>().0.to_vec()
}

impl BuildingModel {
    /// How much of an upright view things built take up, all or only some.
    /// `across` is how far right a place appears.
    pub fn seen_boxes(
        &self,
        across: impl Fn(Point2) -> f64,
        only: Option<&BTreeSet<ElementId>>,
    ) -> BTreeMap<ElementId, SeenBox> {
        let wanted = |id: &ElementId| only.is_none_or(|only| only.contains(id));
        let mut boxes: BTreeMap<ElementId, SeenBox> = BTreeMap::new();
        let mut add = |id: ElementId, p: Point2, z: f64| {
            let p = Point2::new(across(p), z);
            let [a, b] = boxes.entry(id).or_insert([p, p]);
            *a = Point2::new(a.x.min(p.x), a.y.min(p.y));
            *b = Point2::new(b.x.max(p.x), b.y.max(p.y));
        };
        for (id, wall) in self.walls() {
            if wanted(id) {
                for p in wall.outline() {
                    add(*id, p, wall.geometry.base_elevation);
                    add(*id, p, wall.highest());
                }
            }
            for hole in wall.openings().iter().filter(|o| wanted(&o.id)) {
                for p in [hole.from, hole.to].map(|x| wall.geometry.location_line.at(x)) {
                    add(hole.id, p, hole.bottom);
                    add(hole.id, p, hole.top);
                }
            }
        }
        for (id, slab) in self.slabs().iter().filter(|(id, _)| wanted(id)) {
            for p in slab.loops.iter().flatten() {
                add(*id, *p, slab.bottom);
                add(*id, *p, slab.top);
            }
        }
        for (id, component) in self.components().iter().filter(|(id, _)| wanted(id)) {
            for prism in &component.prisms {
                let (low, high) = prism.extent();
                for p in prism.outline.iter().chain(prism.top_outline()) {
                    add(*id, *p, low);
                    add(*id, *p, high);
                }
            }
            for (p, z) in component.strokes.iter().flatten() {
                add(*id, *p, *z);
            }
        }
        boxes
    }
}

/// Which way in plan is to the right on an elevation.
pub(crate) fn rightwards(facing: Facing) -> (f64, f64) {
    match facing {
        Facing::North => (-1.0, 0.0),
        Facing::East => (0.0, 1.0),
        Facing::South => (1.0, 0.0),
        Facing::West => (0.0, -1.0),
    }
}

impl Document {
    pub(crate) fn look_of(&self, side: Side) -> Option<Look> {
        Some(match side {
            Side::Facing(facing) => Look {
                origin: Point2::new(0.0, 0.0),
                right: rightwards(facing),
            },
            Side::Section(id) => {
                let (line, _) = self.section_cut(id).ok()?;
                Look {
                    origin: line.start,
                    right: line.direction_at(0.0),
                }
            }
            Side::Model(_) | Side::Sheet(_) => return None,
        })
    }

    /// What can be measured to on an upright view of some things, and where
    /// each is as seen on it. What is endless goes past `near`.
    pub fn side_references(
        &self,
        side: Side,
        ids: &[ElementId],
        near: Point2,
        model: &BuildingModel,
    ) -> Vec<(SideReference, Line2)> {
        let Some(look) = self.look_of(side) else {
            return vec![];
        };
        let boxes = model.seen_boxes(|p| look.across(p), Some(&ids.iter().copied().collect()));
        let level = |z: f64, [a, b]: [f64; 2]| Line2::new(Point2::new(a, z), Point2::new(b, z));
        let upright = |x: f64, [a, b]: [f64; 2]| Line2::new(Point2::new(x, a), Point2::new(x, b));
        let mut found = vec![];
        for id in ids {
            let mut add = |edge, line: Line2| {
                if line.length() > 1e-3 {
                    found.push((SideReference { element: *id, edge }, line));
                }
            };
            let shape = self.instance(*id).map(|i| &i.shape);
            let lone = match shape {
                Ok(Shape::Level(_)) => {
                    if let Ok(z) = self.elevation(*id) {
                        add(Edge::Line, level(z, [near.x, near.x + 1.0]));
                    }
                    continue;
                }
                Ok(Shape::Grid(grid)) => grid.straight(),
                Ok(Shape::Plane(plane)) if plane.heights.is_some() => {
                    // One that slopes is no distance from anything.
                    if let Some(z) = plane.height() {
                        add(Edge::Line, level(z, [near.x, near.x + 1.0]));
                    }
                    continue;
                }
                Ok(Shape::Plane(plane)) => Some(plane.line),
                _ => None,
            };
            if let Some(line) = lone {
                if look.is_end_on(line) {
                    let x = look.across(line.start);
                    add(Edge::Line, upright(x, [near.y, near.y + 1.0]));
                }
                continue;
            }
            let Some([a, b]) = boxes.get(id) else {
                continue;
            };
            add(Edge::Left, upright(a.x, [a.y, b.y]));
            add(Edge::Right, upright(b.x, [a.y, b.y]));
            add(Edge::Bottom, level(a.y, [a.x, b.x]));
            add(Edge::Top, level(b.y, [a.x, b.x]));
            if let Some(wall) = model.walls().get(id)
                && look.is_end_on(wall.geometry.centerline)
            {
                let x = look.across(wall.geometry.centerline.start);
                add(Edge::Line, upright(x, [a.y, b.y]));
            }
        }
        found
    }

    /// A string of dimensions on an upright view, with its line through a
    /// point. `None` if fewer than two of those are left that are apart.
    pub fn side_measure(
        &self,
        side: Side,
        references: &[SideReference],
        at: Point2,
        model: &BuildingModel,
    ) -> Option<DimensionShape> {
        let ids: BTreeSet<_> = references.iter().map(|r| r.element).collect();
        let ids: Vec<_> = ids.into_iter().collect();
        let known = self.side_references(side, &ids, at, model);
        let line_of = |r: &SideReference| known.iter().find(|(k, _)| k == r).map(|(_, l)| *l);
        let lines = references.iter().filter_map(|r| Some((*r, line_of(r)?)));
        Some(string_of(lines.collect(), at)?.0)
    }

    /// The rooms that a section goes through, and how much of it each takes up.
    /// One that it goes through in several places has the widest first.
    pub fn rooms_cut(&self, side: Side, model: &BuildingModel) -> Vec<(ElementId, Vec<SeenBox>)> {
        // An elevation cuts nothing, and nor do callouts of one.
        let Side::Section(id) = self.whole_side(side) else {
            return vec![];
        };
        let (Ok((line, _)), Ok(steps)) = (self.section_cut(id), self.section_steps(id)) else {
            return vec![];
        };
        let rooms = model.rooms().values().filter(|r| r.scheme.is_none());
        let cut = rooms.filter_map(|room| {
            let space = room.enclosure()?;
            let mut parts: Vec<_> = steps
                .iter()
                .flat_map(|step| {
                    let spans = spans(space, line, step.beyond).into_iter();
                    spans.map(|[a, b]| [a.max(step.from), b.min(step.to), step.beyond])
                })
                .filter(|[a, b, _]| b - a > NARROWEST)
                .map(|[a, b, beyond]| {
                    let middle = crate::section::place(line, (a + b) / 2.0, beyond);
                    let over = room
                        .lids
                        .iter()
                        .filter(|l| crate::is_inside(&l.outline, middle));
                    let over = over.map(|l| l.heights.iter().sum::<f64>() / l.heights.len() as f64);
                    let top = over.fold(room.top, f64::min);
                    [Point2::new(a, room.bottom), Point2::new(b, top)]
                })
                .collect();
            parts.sort_by(|[a, b], [c, d]| (d.x - c.x).total_cmp(&(b.x - a.x)));
            (!parts.is_empty()).then_some((room.id, parts))
        });
        cut.collect()
    }

    /// Where the middle of something is on an upright view.
    pub fn side_anchor(&self, side: Side, id: ElementId, model: &BuildingModel) -> Option<Point2> {
        if self.category(id) == Ok(Category::Rooms) {
            let cut = self.rooms_cut(side, model).into_iter();
            let (_, parts) = cut.into_iter().find(|(room, _)| *room == id)?;
            let [a, b] = parts[0];
            return Some(Point2::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0));
        }
        let look = self.look_of(side)?;
        let boxes = model.seen_boxes(|p| look.across(p), Some(&[id].into()));
        let [a, b] = boxes.get(&id)?;
        Some(Point2::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0))
    }

    /// What a tag on an upright view looks like, of some type or of the one
    /// that a new tag there would be.
    pub fn side_tag(
        &self,
        side: Side,
        (target, at, leader, turn): (ElementId, Point2, bool, crate::TagTurn),
        kind: Option<ElementId>,
        model: &BuildingModel,
    ) -> Option<Annotation> {
        let host = crate::TagHost {
            of: target,
            line: crate::TagLine::default(),
        };
        self.side_tag_about(side, &[host], (at, leader, turn), kind, model)
    }

    fn side_tag_about(
        &self,
        side: Side,
        hosts: &[crate::TagHost],
        (at, leader, turn): (Point2, bool, crate::TagTurn),
        kind: Option<ElementId>,
        model: &BuildingModel,
    ) -> Option<Annotation> {
        let target = hosts.first()?.of;
        let category = self.category(target).ok()?;
        let kind = kind.or_else(|| self.tag_type_for(target));
        let says = |of: ElementId| match model.rooms().get(&of) {
            // What a plan says of it.
            Some(room) if !self.has_tag_label(kind) => Some(Value::Text(room.says().join("\n"))),
            _ => self.tag_says(kind, of, model),
        };
        let ends = hosts.iter().filter_map(|h| {
            Some(crate::TagEnd {
                of: h.of,
                anchor: self.side_anchor(side, h.of, model)?,
                line: h.line,
            })
        });
        let ends: Vec<_> = ends.collect();
        Some(Annotation::Tag {
            at,
            value: self.tag_says_all(hosts, says),
            category,
            target: ends.first()?.anchor,
            ends,
            leader,
            angle: self.side_tag_angle(side, turn, target, model),
            arrow: self.tag_arrow(kind),
        })
    }

    /// Everything written or drawn on an upright view, each in the category
    /// that it belongs to, as it looks where each millimetre on paper is so
    /// many. What is about something that is not there is left out.
    pub fn written_on(
        &self,
        side: Side,
        paper: f64,
        model: &BuildingModel,
    ) -> Vec<(ElementId, Annotation)> {
        let drawn = self.drawn_on(side, paper).into_iter();
        let mut all: Vec<_> = drawn
            .map(|(id, category, drawn)| (id, Annotation::Drawn(category, drawn)))
            .collect();
        let is_about_edges = |d: &Draft| {
            matches!(
                d,
                Draft::SideAngle { .. } | Draft::SideRadius { .. } | Draft::SideSpot { .. }
            )
        };
        let needed = self.instances().filter_map(|(_, i)| match &i.shape {
            Shape::Drafting(d) if d.side == Some(side) && is_about_edges(&d.kind) => {
                Some(d.kind.needs())
            }
            _ => None,
        });
        let edges = self.edges_on(side, &needed.flatten().collect(), model);
        let survey = self.survey();
        let about = self.instances().filter_map(|(id, i)| {
            let Shape::Drafting(d) = &i.shape else {
                return None;
            };
            let is_there = |id: &ElementId| model.includes(self, *id);
            let needs = d.kind.needs();
            let shows = match d.kind {
                // About those of them that are.
                Draft::Tag { .. } => needs.iter().any(is_there),
                _ => needs.iter().all(is_there),
            };
            if d.side != Some(side) || !shows {
                return None;
            }
            let annotation = match &d.kind {
                Draft::Dimension { references, at } => {
                    let mut shape = self.side_measure(side, references, *at, model)?;
                    shape.style = self.dimension_style(i.type_id).unwrap_or_default();
                    Annotation::Dimension(shape)
                }
                Draft::Tag {
                    at, leader, turn, ..
                } => {
                    let mut hosts = i.shape.tag_hosts();
                    hosts.retain(|h| is_there(&h.of));
                    let how = (*at, *leader, *turn);
                    self.side_tag_about(side, &hosts, how, Some(i.type_id), model)?
                }
                Draft::Height { of: Some(of), .. } => {
                    let now = self.height_now(side, &d.kind, of, model)?;
                    Annotation::Drawn(d.kind.category(), now.plainly(paper)?)
                }
                Draft::SideAngle { edges: of, at } => {
                    let [a, b] = of.map(|e| edges.edge(&e).map(|e| e.line));
                    let drawn = crate::angle_between([a?, b?], *at, paper)?;
                    let drawn = self.styled_as(None, i.type_id, drawn);
                    Annotation::Drawn(d.kind.category(), drawn)
                }
                Draft::SideRadius { edge, at, says } => {
                    let curve = edges.curve(edge)?;
                    let drawn = curve.measured(*at, *says, paper);
                    let drawn = self.styled_as(Some(curve.length(*says)), i.type_id, drawn);
                    Annotation::Drawn(d.kind.category(), drawn)
                }
                Draft::SideSpot {
                    edge,
                    share,
                    to,
                    at,
                    says,
                } => {
                    let edge = edges.edge(edge)?;
                    let now = edge.place(*share);
                    let at = Point2::new(at.x + now.x - to.x, at.y + now.y - to.y);
                    let drawn = edge.told((now, at), *says, (&edges.plane?, &survey), paper);
                    let drawn = drawn.unwrap_or_else(|| crate::Drawn {
                        label: Some((at, "?".into())),
                        ..Default::default()
                    });
                    Annotation::Drawn(d.kind.category(), drawn)
                }
                _ => return None,
            };
            Some((id, annotation))
        });
        all.extend(about);
        all
    }

    /// A height as it is now that what it is about may have moved, with its
    /// writing as far from it as ever.
    fn height_now(
        &self,
        side: Side,
        was: &Draft,
        of: &SideReference,
        model: &BuildingModel,
    ) -> Option<Draft> {
        let Draft::Height { at, to, .. } = *was else {
            return None;
        };
        let known = self.side_references(side, &[of.element], to, model);
        let (_, line) = known.iter().find(|(r, _)| r == of)?;
        let z = line.start.y;
        Some(Draft::Height {
            at: Point2::new(at.x, at.y + z - to.y),
            to: Point2::new(to.x, z),
            of: Some(*of),
        })
    }

    /// The tops, undersides and levels among some things that are near a place
    /// on an upright view, the nearest first.
    pub fn heights_near(
        &self,
        side: Side,
        ids: &[ElementId],
        (at, reach): (Point2, f64),
        model: &BuildingModel,
    ) -> Vec<(SideReference, f64)> {
        let all = self.side_references(side, ids, at, model).into_iter();
        let is_level = |r: &SideReference, line: &Line2| match r.edge {
            Edge::Top | Edge::Bottom => true,
            Edge::Line => line.start.y == line.end.y,
            Edge::Left | Edge::Right => false,
        };
        let near = all.filter(|(r, line)| {
            let (low, high) = (line.start.x - reach, line.end.x + reach);
            is_level(r, line)
                && (line.start.y - at.y).abs() <= reach
                && (low..=high).contains(&at.x)
        });
        let mut near: Vec<_> = near.map(|(r, line)| (r, line.start.y)).collect();
        // Of two as near, what is built rather than the level it is on.
        let order =
            |(r, z): &(SideReference, f64)| ((z - at.y).abs().round(), r.edge == Edge::Line);
        near.sort_by(|a, b| {
            let (a, b) = (order(a), order(b));
            a.0.total_cmp(&b.0).then(a.1.cmp(&b.1))
        });
        near
    }

    /// Elements that have a tag on an upright view.
    pub fn tagged_on(&self, side: Side) -> BTreeSet<ElementId> {
        let tags = self
            .instances()
            .filter(|(_, i)| matches!(&i.shape, Shape::Drafting(d) if d.side == Some(side)));
        tags.flat_map(|(_, i)| i.shape.tag_hosts())
            .map(|h| h.of)
            .collect()
    }
}

impl Shape {
    /// What it is a tag of, if it is one.
    pub(crate) fn tagged(&self) -> Option<ElementId> {
        match self {
            Self::Tag(tag) => Some(tag.target),
            Self::Drafting(d) => match d.kind {
                Draft::Tag { target, .. } => Some(target),
                _ => None,
            },
            _ => None,
        }
    }
}

impl Annotation {
    /// What it belongs to.
    pub fn category(&self) -> Category {
        match self {
            Self::Dimension(_) => Category::Dimensions,
            Self::Tag { .. } => Category::Tags,
            Self::Note(_) => Category::TextNotes,
            Self::Drawn(category, _) => *category,
        }
    }
}
