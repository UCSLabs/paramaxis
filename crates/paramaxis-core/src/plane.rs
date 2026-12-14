//! Flat surfaces to draw on, and the lines drawn on them, which every view
//! shows where they are in space.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::document::{Document, wrong_kind};
use crate::geometry::{carry_run, check_run, run, run_points};
use crate::model::{Record, Shape};
use crate::transaction::check_straight;
use crate::{Category, ElementId, Error, Line2, Point2, Result, Transaction, Transform};

/// A surface to draw on. One that belongs to something goes where that goes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum WorkPlane {
    Level(ElementId),
    /// That of a reference plane, or upright through a grid.
    Datum(ElementId),
    /// Level, at an elevation.
    Flat(f64),
    /// Upright, through a straight line in plan.
    Upright(Line2),
}

/// Where a work plane is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Surface {
    /// At an elevation. Places on it are as in plan.
    Flat(f64),
    /// Through a line in plan. Places on it are how far along that line they
    /// are, and their elevation.
    Upright(Line2),
}

impl Surface {
    /// Where a place on it is in plan, and its elevation.
    pub fn locate(&self, p: Point2) -> (Point2, f64) {
        match self {
            Self::Flat(z) => (p, *z),
            Self::Upright(line) => {
                let (x, y) = line.direction_at(0.0);
                let at = Point2::new(line.start.x + x * p.x, line.start.y + y * p.x);
                (at, p.y)
            }
        }
    }

    /// The place on it that is nearest to a point.
    pub fn nearest(&self, at: Point2, elevation: f64) -> Point2 {
        match self {
            Self::Flat(_) => at,
            Self::Upright(line) => {
                let (x, y) = line.direction_at(0.0);
                let (dx, dy) = (at.x - line.start.x, at.y - line.start.y);
                Point2::new(dx * x + dy * y, elevation)
            }
        }
    }

    pub fn is_flat(&self) -> bool {
        matches!(self, Self::Flat(_))
    }
}

/// Lines through some points on a plane, one after the other.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelLine {
    pub plane: WorkPlane,
    pub points: Vec<Point2>,
    pub dashed: bool,
    /// How each part curves, as [`Line2::bulge`]. Empty if all are straight.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bulges: Vec<f64>,
}

/// Lengths of the dashes, and of the gaps between them.
const DASH: (f64, f64) = (200.0, 100.0);

/// More than this many would only be a grey line.
const MOST_DASHES: f64 = 2000.0;

impl ModelLine {
    pub(crate) fn check(&self) -> Result<()> {
        if let WorkPlane::Flat(z) = self.plane
            && !z.is_finite()
        {
            return Err(Error::InvalidValue("a plane needs a height".into()));
        }
        if let WorkPlane::Upright(line) = self.plane {
            check_straight(line)?;
        }
        check_run(&self.points, &self.bulges)
    }

    /// Its parts, on the plane.
    pub fn lines(&self) -> Vec<Line2> {
        run(&self.points, &self.bulges)
    }

    pub fn length(&self) -> f64 {
        self.lines().into_iter().map(Line2::length).sum()
    }

    /// What there is to see of it, on the plane.
    fn strokes(&self) -> Vec<[Point2; 2]> {
        let points = run_points(&self.points, &self.bulges);
        let whole = points.windows(2).map(|w| [w[0], w[1]]);
        let (dash, gap) = DASH;
        if !self.dashed || self.length() > MOST_DASHES * (dash + gap) {
            return whole.collect();
        }
        let mut strokes = vec![];
        // How far through a dash and gap the last corner was.
        let mut begun = 0.0;
        for [a, b] in whole {
            let side = Line2::new(a, b);
            let length = side.length();
            let mut from = -begun;
            while from < length {
                let (low, high) = (from.max(0.0), (from + dash).min(length));
                if high > low {
                    strokes.push([side.at(low), side.at(high)]);
                }
                from += dash + gap;
            }
            begun = (begun + length) % (dash + gap);
        }
        strokes
    }
}

impl Document {
    /// Where a work plane is, or an error if what it belongs to has gone.
    pub fn surface(&self, plane: &WorkPlane) -> Result<Surface> {
        Ok(match plane {
            WorkPlane::Level(id) => Surface::Flat(self.level(*id)?.elevation),
            WorkPlane::Datum(id) if let Some(z) = self.plane_height(*id) => Surface::Flat(z),
            WorkPlane::Datum(id) => Surface::Upright(match &self.instance(*id)?.shape {
                Shape::Grid(grid) if grid.straight().is_none() => {
                    let why = "a grid that curves or turns is not a flat surface to draw on";
                    return Err(Error::InvalidValue(why.into()));
                }
                Shape::Grid(grid) => grid.line,
                Shape::Plane(plane) if plane.heights.is_some() => {
                    let why = "nothing can be drawn on a plane that slopes yet";
                    return Err(Error::InvalidValue(why.into()));
                }
                Shape::Plane(plane) => plane.line,
                _ => return Err(wrong_kind(*id, "grid or reference plane")),
            }),
            WorkPlane::Flat(z) => Surface::Flat(*z),
            WorkPlane::Upright(line) => Surface::Upright(*line),
        })
    }

    /// What to call a work plane.
    pub fn plane_name(&self, plane: &WorkPlane) -> String {
        let named = |kind, id: &ElementId| match self.name(*id) {
            Ok("") | Err(_) => format!("{kind} (not named)"),
            Ok(name) => format!("{kind}: {name}"),
        };
        match plane {
            WorkPlane::Level(id) => named("Level", id),
            WorkPlane::Datum(id) if self.category(*id) == Ok(Category::Grids) => named("Grid", id),
            WorkPlane::Datum(id) => named("Reference plane", id),
            WorkPlane::Flat(z) => format!("Level surface at {z:.0} mm"),
            WorkPlane::Upright(_) => "Upright surface".into(),
        }
    }

    /// Every level, grid and reference plane that does not slope, as something
    /// to draw on.
    pub fn work_planes(&self) -> Vec<WorkPlane> {
        let levels = self.levels().into_iter().map(WorkPlane::Level);
        let grids = self.straight_grids().into_iter();
        let upright = grids.chain(self.reference_planes());
        let level = self.sloping_planes().into_iter();
        let level = level.map(|(id, ..)| id);
        let level = level.filter(|id| self.plane_height(*id).is_some());
        levels
            .chain(upright.map(|(id, _)| id).chain(level).map(WorkPlane::Datum))
            .collect()
    }

    /// The plane that something is, or lies on: a datum, a section, the
    /// outside of a straight wall, the top of a level floor, or a model line.
    pub fn plane_of(&self, id: ElementId) -> Result<WorkPlane> {
        let none = || Error::InvalidValue("that has no flat surface to draw on".into());
        Ok(match &self.instance(id)?.shape {
            Shape::Level(_) => WorkPlane::Level(id),
            Shape::Grid(grid) if grid.straight().is_none() => return Err(none()),
            Shape::Plane(plane) if plane.heights.is_some() && plane.height().is_none() => {
                return Err(none());
            }
            Shape::Grid(_) | Shape::Plane(_) => WorkPlane::Datum(id),
            Shape::Line(line) => line.plane,
            Shape::Text(text) => text.plane,
            Shape::Section(_) => WorkPlane::Upright(self.section_cut(id)?.0),
            Shape::Wall(wall) if wall.slant == 0.0 => {
                let face = self.wall_geometry(id)?.exterior_face;
                if face.is_arc() {
                    return Err(none());
                }
                WorkPlane::Upright(face)
            }
            Shape::Slab(slab) if slab.profile.is_none() && slab.slopes.is_empty() => {
                let top = match self.category(id)? {
                    // Measured to its underside, where the others are to their tops.
                    Category::Floors => 0.0,
                    _ => self.structure(self.type_of(id)?)?.width(),
                };
                WorkPlane::Flat(self.elevation(id)? + top)
            }
            _ => return Err(none()),
        })
    }

    pub fn model_line(&self, id: ElementId) -> Result<&ModelLine> {
        match &self.instance(id)?.shape {
            Shape::Line(line) => Ok(line),
            _ => Err(wrong_kind(id, "model line")),
        }
    }

    pub fn model_lines(&self) -> impl Iterator<Item = (ElementId, &ModelLine)> {
        self.instances().filter_map(|(id, i)| match &i.shape {
            Shape::Line(line) => Some((id, line)),
            _ => None,
        })
    }

    /// The points along a model line, in plan and by elevation, with its curves
    /// divided up.
    pub fn model_line_points(&self, id: ElementId) -> Result<Vec<(Point2, f64)>> {
        let line = self.model_line(id)?;
        let surface = self.surface(&line.plane)?;
        let points = run_points(&line.points, &line.bulges).into_iter();
        Ok(points.map(|p| surface.locate(p)).collect())
    }

    /// The grid or reference plane that a model line or text is on.
    pub(crate) fn datum_under(&self, id: ElementId) -> Option<ElementId> {
        match self.plane_under(id)? {
            WorkPlane::Datum(datum) => Some(*datum),
            _ => None,
        }
    }

    pub(crate) fn model_line_shape(&self, id: ElementId) -> Option<crate::ComponentShape> {
        let line = self.model_line(id).ok()?;
        let surface = self.surface(&line.plane).ok()?;
        let strokes = line.strokes().into_iter();
        Some(crate::ComponentShape {
            id,
            category: Category::Lines,
            position: surface.locate(line.points[0]).0,
            prisms: vec![],
            symbol: vec![],
            lines: vec![],
            strokes: strokes.map(|s| s.map(|p| surface.locate(p))).collect(),
            cloud: None,
        })
    }

    /// The same line after a move in plan. One on a datum stays on it.
    pub(crate) fn transformed_line(&self, line: &ModelLine, by: &Transform) -> Result<ModelLine> {
        let mut line = line.clone();
        if let WorkPlane::Upright(through) = &mut line.plane {
            *through = by.apply_line(*through);
            return Ok(line);
        }
        let surface = self.surface(&line.plane)?;
        carry_run(&mut line.points, &mut line.bulges, |p| {
            let (at, z) = surface.locate(p);
            surface.nearest(by.apply(at), z)
        });
        line.check()?;
        Ok(line)
    }
}

impl Transaction<'_> {
    /// Draws lines through some points on a plane.
    pub fn create_model_line(
        &mut self,
        plane: WorkPlane,
        points: Vec<Point2>,
        dashed: bool,
    ) -> Result<ElementId> {
        self.create_model_curve(plane, points, vec![], dashed)
    }

    /// The same where some of them curve, as [`Line2::bulge`] says.
    pub fn create_model_curve(
        &mut self,
        plane: WorkPlane,
        points: Vec<Point2>,
        bulges: Vec<f64>,
        dashed: bool,
    ) -> Result<ElementId> {
        self.surface(&plane)?;
        let line = ModelLine {
            plane,
            points,
            dashed,
            bulges,
        };
        line.check()?;
        self.add_to(Category::Lines, Shape::Line(line))
    }

    /// Puts a model line or text on another plane, as near as it can be to
    /// where it was.
    pub fn set_work_plane(&mut self, id: ElementId, plane: WorkPlane) -> Result<()> {
        let to = self.surface(&plane)?;
        let from = self.plane_under(id).copied();
        let was = self.surface(&from.ok_or_else(|| wrong_kind(id, "model line or text"))?)?;
        if was.is_flat() != to.is_flat() {
            return Err(Error::InvalidValue(
                "it can only go on a plane that faces the same way".into(),
            ));
        }
        if self.model_text(id).is_ok() {
            return self.move_text_to(id, plane);
        }
        let mut line = self.model_line(id)?.clone();
        line.plane = plane;
        carry_run(&mut line.points, &mut line.bulges, |p| {
            let (at, z) = was.locate(p);
            to.nearest(at, z)
        });
        line.check()?;
        self.edit_line(id, line)
    }

    pub fn set_line_dashed(&mut self, id: ElementId, dashed: bool) -> Result<()> {
        let line = self.model_line(id)?.clone();
        self.edit_line(id, ModelLine { dashed, ..line })
    }

    /// Puts copies of lines on the copies of their planes, where there are such.
    pub(crate) fn follow_planes(&mut self, copies: &BTreeMap<ElementId, ElementId>) -> Result<()> {
        for (id, copy) in copies {
            let datum = self.datum_under(*id).and_then(|d| copies.get(&d));
            if let Some(datum) = datum {
                let plane = WorkPlane::Datum(*datum);
                if let Ok(text) = self.model_text(*id) {
                    let text = crate::ModelText {
                        plane,
                        ..text.clone()
                    };
                    self.set_model_text(*copy, text)?;
                    continue;
                }
                let line = self.model_line(*id)?.clone();
                self.edit_line(*copy, ModelLine { plane, ..line })?;
            }
        }
        Ok(())
    }

    /// Draws a model or detail line through other points, curving as
    /// [`Line2::bulge`] says.
    pub fn set_run(&mut self, id: ElementId, points: Vec<Point2>, bulges: Vec<f64>) -> Result<()> {
        if self.draft(id).is_some() {
            self.check_unpinned([&id])?;
        }
        let instance = self.with_run(id, points, bulges)?;
        self.write(id, Some(Record::Instance(instance)));
        Ok(())
    }

    /// Another line just like a model or detail line, through other points.
    pub fn add_run(
        &mut self,
        like: ElementId,
        points: Vec<Point2>,
        bulges: Vec<f64>,
    ) -> Result<ElementId> {
        let mut instance = self.with_run(like, points, bulges)?;
        instance.pinned = false;
        Ok(self.add(Record::Instance(instance)))
    }

    fn with_run(
        &self,
        id: ElementId,
        to: Vec<Point2>,
        curves: Vec<f64>,
    ) -> Result<crate::model::Instance> {
        check_run(&to, &curves)?;
        let mut instance = self.instance(id)?.clone();
        let (points, bulges) = match &mut instance.shape {
            Shape::Line(line) => (&mut line.points, &mut line.bulges),
            Shape::Drafting(crate::drafting::Drafting {
                kind: crate::Draft::Line { points, bulges, .. },
                ..
            }) => (points, bulges),
            Shape::Drafting(drafting) => {
                let straight = curves.iter().all(|b| *b == 0.0);
                match &mut drafting.kind {
                    crate::Draft::Matchline { points, .. } if straight => *points = to,
                    crate::Draft::Cloud { outline, .. } if straight => {
                        let [first, .., last] = to[..] else {
                            return Err(wrong_kind(id, "line"));
                        };
                        if Line2::new(first, last).length() > crate::geometry::MIN_SIZE {
                            return Err(Error::InvalidValue(
                                "a revision cloud has to go back to where it starts".into(),
                            ));
                        }
                        *outline = to;
                        outline.pop();
                    }
                    crate::Draft::Matchline { .. } | crate::Draft::Cloud { .. } => {
                        return Err(Error::InvalidValue(
                            "the lines of these have to be straight".into(),
                        ));
                    }
                    _ => return Err(wrong_kind(id, "detail line")),
                }
                drafting.kind.check()?;
                return Ok(instance);
            }
            _ => return Err(wrong_kind(id, "model or detail line")),
        };
        (*points, *bulges) = (to, curves);
        Ok(instance)
    }

    fn edit_line(&mut self, id: ElementId, line: ModelLine) -> Result<()> {
        let mut instance = self.instance(id)?.clone();
        instance.shape = Shape::Line(line);
        self.write(id, Some(Record::Instance(instance)));
        Ok(())
    }
}
