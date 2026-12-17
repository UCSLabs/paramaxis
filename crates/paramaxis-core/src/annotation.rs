//! Dimensions, tags and text. They belong to one view, and what dimensions and
//! tags say is worked out from the model each time.

use serde::{Deserialize, Serialize};

use crate::document::wrong_kind;
use crate::model::Shape;
use crate::{
    BuildingModel, BuiltIn, Category, Column, Document, ElementId, Error, Line2, Point2, Result,
    Value,
};

/// Something for a dimension to measure to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reference {
    pub element: ElementId,
    pub part: Part,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Part {
    /// The middle of a wall, door, window or opening, or a grid line.
    Centre,
    /// Faces of a wall.
    Exterior,
    Interior,
    /// Edges of a door, window or opening, the first being nearer the start of
    /// its wall.
    Near,
    Far,
}

/// A string of dimensions as it is now.
#[derive(Debug, Clone, PartialEq)]
pub struct DimensionShape {
    /// Where each reference meets the line, in order along it.
    pub points: Vec<Point2>,
    /// From each reference to the line.
    pub witnesses: Vec<Line2>,
    /// The distance between each point and the next.
    pub lengths: Vec<f64>,
    /// What each point is measured to.
    pub references: Vec<Reference>,
    /// Which lengths are locked, if it is known.
    pub locked: Vec<bool>,
    /// Whether they are all kept the same.
    pub is_equal: bool,
    /// Whether it says that, and not how long each is.
    pub says_equal: bool,
    pub style: crate::DimensionStyle,
}

impl DimensionShape {
    /// What is written over one of its lengths.
    pub fn text(&self, length: f64) -> String {
        match self.says_equal {
            true => "EQ".into(),
            false => self.style.says(length),
        }
    }

    /// What is written over one of its lengths, and under it.
    pub fn text_apart(&self, length: f64) -> (String, Option<String>) {
        match self.says_equal {
            true => ("EQ".into(), None),
            false => self.style.says_apart(length),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Annotation {
    Dimension(DimensionShape),
    Tag {
        at: Point2,
        /// What it says, if its element has anything there.
        value: Option<Value>,
        /// What it is about, and where that is.
        category: Category,
        target: Point2,
        leader: bool,
        /// Each thing that it is about, the first among them, and how the line
        /// to it goes if that shows.
        ends: Vec<crate::TagEnd>,
        /// Which way it runs, in radians. Never upside down.
        angle: f64,
        /// Whether its lines end in arrowheads.
        arrow: bool,
    },
    Note(crate::NoteShape),
    /// Lines and writing, with the category they belong to.
    Drawn(Category, crate::Drawn),
}

/// A string of dimensions square to the first of some lines, through a point,
/// and what each place along it is measured to.
pub(crate) fn string_of<R: Copy>(
    lines: Vec<(R, Line2)>,
    at: Point2,
) -> Option<(DimensionShape, Vec<R>)> {
    let (dx, dy) = lines.first()?.1.direction_at(0.0);
    // Always read from left to right, or failing that upwards.
    let back = dy > 1e-6 || (dy.abs() <= 1e-6 && dx < 0.0);
    let (ux, uy) = if back { (dy, -dx) } else { (-dy, dx) };
    let mut marks: Vec<(f64, Line2, R)> = lines
        .into_iter()
        .filter(|(_, l)| {
            let (x, y) = l.direction_at(0.0);
            (x * dy - y * dx).abs() < 1e-4
        })
        .map(|(r, l)| ((l.start.x - at.x) * ux + (l.start.y - at.y) * uy, l, r))
        .collect();
    marks.sort_by(|a, b| a.0.total_cmp(&b.0));
    marks.dedup_by(|a, b| (a.0 - b.0).abs() < 0.5);
    if marks.len() < 2 {
        return None;
    }
    let point = |along: f64| Point2::new(at.x + ux * along, at.y + uy * along);
    let references = marks.iter().map(|(_, _, r)| *r).collect();
    let shape = DimensionShape {
        points: marks.iter().map(|(along, ..)| point(*along)).collect(),
        witnesses: marks
            .iter()
            .map(|(along, line, _)| Line2::new(line.nearest(point(*along)), point(*along)))
            .collect(),
        lengths: marks.windows(2).map(|w| w[1].0 - w[0].0).collect(),
        references: vec![],
        locked: vec![],
        is_equal: false,
        says_equal: false,
        style: Default::default(),
    };
    Some((shape, references))
}

/// What a tag says about a category of element.
pub(crate) fn tagged_by(category: Category) -> Column {
    match category {
        Category::Doors | Category::Windows | Category::WallOpenings => {
            Column::Parameter(BuiltIn::Mark.into())
        }
        Category::Rooms | Category::Areas => Column::Parameter(BuiltIn::Name.into()),
        _ => Column::Type,
    }
}

/// Starts another line in the label of a tag.
const NEW_LINE: &str = "New line";

/// What is wrong with the label of a type of tag, if anything.
pub(crate) fn check_label(doc: &Document, label: &str) -> Result<()> {
    let known: std::collections::BTreeSet<String> = Category::ALL
        .iter()
        .flat_map(|c| doc.schedule_columns(*c))
        .map(|(_, name, _)| name.to_lowercase())
        .collect();
    let mut rest = label;
    while let Some((_, after)) = rest.split_once('{') {
        let (name, after) = after
            .split_once('}')
            .ok_or_else(|| Error::InvalidValue("a \"{\" in it has no \"}\"".into()))?;
        let name = name.trim();
        if !name.eq_ignore_ascii_case(NEW_LINE) && !known.contains(&name.to_lowercase()) {
            return Err(Error::InvalidValue(format!(
                "nothing has a parameter called {name:?}"
            )));
        }
        rest = after;
    }
    Ok(())
}

impl Document {
    /// The label of a type of tag, if it has one of its own.
    fn tag_label(&self, kind: ElementId) -> Option<&str> {
        match self
            .type_record(kind)
            .ok()?
            .values
            .get(&BuiltIn::TagLabel.into())?
        {
            Value::Text(label) => Some(label.as_str()).filter(|l| !l.is_empty()),
            _ => None,
        }
    }

    /// Whether the lines of a type of tag end in arrowheads.
    pub fn tag_arrow(&self, kind: Option<ElementId>) -> bool {
        let values = kind
            .and_then(|k| self.type_record(k).ok())
            .map(|t| &t.values);
        let value = values.and_then(|v| v.get(&BuiltIn::TagArrow.into()));
        matches!(value, Some(Value::YesNo(true)))
    }

    pub(crate) fn has_tag_label(&self, kind: Option<ElementId>) -> bool {
        kind.is_some_and(|k| self.tag_label(k).is_some())
    }

    /// What a tag of some type says about an element: what the type's label
    /// asks for, or else what is usual for its category.
    pub(crate) fn tag_says(
        &self,
        kind: Option<ElementId>,
        target: ElementId,
        model: &BuildingModel,
    ) -> Option<Value> {
        let category = self.category(target).ok()?;
        let Some(label) = kind.and_then(|k| self.tag_label(k)) else {
            return self.schedule_value(&[target], tagged_by(category), false, model);
        };
        let known = self.schedule_columns(category);
        let (mut out, mut rest) = (String::new(), label);
        while let Some((before, after)) = rest.split_once('{') {
            let (name, after) = after.split_once('}')?;
            out += before;
            let name = name.trim();
            if name.eq_ignore_ascii_case(NEW_LINE) {
                out.push('\n');
            } else if let Some((column, ..)) =
                known.iter().find(|(_, n, _)| n.eq_ignore_ascii_case(name))
            {
                // What it does not have is left out.
                let value = self.schedule_value(&[target], *column, false, model);
                out += &self
                    .named(value)
                    .map_or(String::new(), |v| crate::schedule::plain(&v));
            }
            rest = after;
        }
        out += rest;
        let lines = out.lines().map(str::trim).filter(|l| !l.is_empty());
        Some(Value::Text(lines.collect::<Vec<_>>().join("\n")))
    }

    /// The type that a new tag of something gets: that of the last one made
    /// for anything of its category.
    pub fn tag_type_for(&self, target: ElementId) -> Option<ElementId> {
        let category = self.category(target).ok()?;
        let tags = self.instances().filter(|(_, i)| {
            let about = i.shape.tagged();
            about.is_some_and(|t| self.category(t) == Ok(category))
        });
        tags.max_by_key(|(id, _)| *id).map(|(_, i)| i.type_id)
    }

    /// Where a reference is now. `None` if it is gone, or curved.
    pub fn reference_line(
        &self,
        reference: Reference,
        model: Option<&BuildingModel>,
    ) -> Option<Line2> {
        let Reference { element, part } = reference;
        let line = match &self.instance(element).ok()?.shape {
            Shape::Grid(grid) => grid.straight()?,
            Shape::Plane(plane) if plane.heights.is_none() => plane.line,
            Shape::Part(of) => {
                let host = self.wall_shape(of.host).ok();
                let crate::PartShape::Wall(shape) =
                    self.part_shape(element, of, host.as_ref(), None)?
                else {
                    return None;
                };
                match part {
                    Part::Exterior => shape.exterior_face(),
                    Part::Interior => shape.interior_face(),
                    _ => shape.geometry.centerline,
                }
            }
            Shape::Wall(_) => {
                let g = self.wall_geometry(element).ok()?;
                match part {
                    Part::Exterior => g.exterior_face,
                    Part::Interior => g.interior_face,
                    _ => g.centerline,
                }
            }
            Shape::Opening(opening) => {
                let own;
                let shape = match model.and_then(|m| m.walls().get(&opening.host)) {
                    Some(shape) => shape,
                    None => {
                        own = self.wall_shape(opening.host).ok()?;
                        &own
                    }
                };
                let o = shape.openings().iter().find(|o| o.id == element)?;
                let [a, b] = shape.across(match part {
                    Part::Near => o.from,
                    Part::Far => o.to,
                    _ => (o.from + o.to) / 2.0,
                });
                Line2::new(a, b)
            }
            _ => return None,
        };
        (!line.is_arc()).then_some(line)
    }

    /// A string of dimensions square to its first reference, with the line
    /// passing through a point. `None` if fewer than two references are left
    /// that are parallel and apart.
    pub fn measure(
        &self,
        references: &[Reference],
        at: Point2,
        model: Option<&BuildingModel>,
    ) -> Option<DimensionShape> {
        let lines = references.iter();
        let lines: Vec<_> = lines
            .filter_map(|r| Some((*r, self.reference_line(*r, model)?)))
            .collect();
        let (mut shape, references) = string_of(lines, at)?;
        shape.references = references;
        Some(shape)
    }

    /// Whether it was placed from a family by itself, and not in a wall.
    pub fn is_component(&self, id: ElementId) -> bool {
        let is_component = |i: &crate::model::Instance| matches!(i.shape, Shape::Component(_));
        let is_post = self.structural(id).is_ok_and(|s| s.host().is_none());
        self.instance(id).is_ok_and(is_component) || is_post
    }

    /// The middle of an element in plan.
    pub fn anchor(&self, id: ElementId) -> Option<Point2> {
        let points = self.plan_extent(id);
        let count = points.len() as f64;
        let sum = points
            .iter()
            .fold((0.0, 0.0), |s, p| (s.0 + p.x, s.1 + p.y));
        (count > 0.0).then(|| Point2::new(sum.0 / count, sum.1 / count))
    }

    /// Everything written in a view. Dimensions that no longer measure
    /// anything are left out.
    pub fn annotations(
        &self,
        view: ElementId,
        model: &BuildingModel,
    ) -> Vec<(ElementId, Annotation)> {
        let whole = self.whole_view(view);
        let numbers = self.keynote_numbers(crate::Placed::Plan(view));
        let shown = self.instances().filter_map(|(id, i)| {
            let annotation = match &i.shape {
                Shape::Dimension(d)
                    if d.view == whole
                        && d.references.iter().all(|r| model.includes(self, r.element)) =>
                {
                    let mut shape = self.measure(&d.references, d.at, Some(model))?;
                    shape.style = self.dimension_style(i.type_id).unwrap_or_default();
                    Annotation::Dimension(self.held(d, shape))
                }
                Shape::Tag(tag) if tag.view == whole => {
                    let mut hosts = i.shape.tag_hosts();
                    hosts.retain(|h| model.includes(self, h.of));
                    let category = self.category(hosts.first()?.of).ok()?;
                    let ends = hosts.iter().filter_map(|h| {
                        Some(crate::TagEnd {
                            of: h.of,
                            anchor: self.anchor(h.of)?,
                            line: h.line,
                        })
                    });
                    let ends: Vec<_> = ends.collect();
                    let says = |of| self.tag_says(Some(i.type_id), of, model);
                    Annotation::Tag {
                        at: tag.at,
                        value: self.tag_says_all(&hosts, says),
                        category,
                        target: ends.first()?.anchor,
                        ends,
                        leader: tag.leader,
                        angle: self.tag_angle(tag.turn, tag.target),
                        arrow: self.tag_arrow(Some(i.type_id)),
                    }
                }
                Shape::Drafting(d)
                    if (d.view == Some(whole)
                        || matches!(
                            d.kind,
                            crate::Draft::Matchline {
                                everywhere: true,
                                ..
                            }
                        ))
                        && d.kind.needs().iter().all(|n| model.includes(self, *n)) =>
                {
                    let drawn = match &d.kind {
                        crate::Draft::Region(shape) => {
                            let paper = f64::from(self.view_scale(view).unwrap_or(100));
                            let style = self.region_style(i.type_id).ok()?;
                            self.region_drawn(shape, style, i.line_style, paper)
                        }
                        cloud @ crate::Draft::Cloud { .. } => {
                            let paper = f64::from(self.view_scale(view).unwrap_or(100));
                            let on = self.sheet_of(crate::Placed::Plan(view));
                            self.cloud_drawn(cloud, paper, on)?
                        }
                        kind @ (crate::Draft::Item { .. } | crate::Draft::Sign { .. }) => {
                            let paper = f64::from(self.view_scale(view).unwrap_or(100));
                            self.item_as_placed(kind, paper, Some(id))?
                        }
                        kind => match crate::keynotes::numbered(self, kind, &numbers) {
                            Some(numbered) => self.drawn(view, &numbered, Some(model))?,
                            None => {
                                self.styled(kind, i.type_id, self.drawn(view, kind, Some(model))?)
                            }
                        },
                    };
                    Annotation::Drawn(d.kind.category(), drawn)
                }
                Shape::Note(n) if n.view == whole => {
                    Annotation::Note(self.note_shape(&n.note, i.type_id))
                }
                Shape::Site(crate::site::Site::Labels { level, ends, .. })
                    if self
                        .view_kind(view)
                        .is_ok_and(|k| k.level() == *level && k.scheme().is_none()) =>
                {
                    Annotation::Drawn(Category::ContourLabels, self.contour_drawn(id, ends))
                }
                _ => return None,
            };
            Some((id, annotation))
        });
        shown.collect()
    }

    /// Elements that have a tag in a view.
    pub fn tagged(&self, view: ElementId) -> Vec<ElementId> {
        let view = self.whole_view(view);
        let tags = self
            .instances()
            .filter(|(_, i)| matches!(&i.shape, Shape::Tag(tag) if tag.view == view));
        tags.flat_map(|(_, i)| i.shape.tag_hosts())
            .map(|h| h.of)
            .collect()
    }

    pub(crate) fn tag_has_leader(&self, id: ElementId) -> Result<bool> {
        match &self.instance(id)?.shape {
            Shape::Tag(tag) => Ok(tag.leader),
            Shape::Drafting(crate::drafting::Drafting {
                kind: crate::Draft::Tag { leader, .. },
                ..
            }) => Ok(*leader),
            _ => Err(wrong_kind(id, "tag")),
        }
    }
}
