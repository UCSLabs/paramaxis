//! Scope boxes: named rectangles in plan that the views using them are
//! cropped to, so that many views can be cropped alike and moved together.

use serde::{Deserialize, Serialize};

use crate::model::{Record, Shape};
use crate::view::{check_crop, ordered};
use crate::{
    Category, Document, ElementId, Error, Line2, Point2, Result, SectionBox, Side, Transaction,
};

/// The height a scope box is to begin with.
pub const USUAL_HEIGHT: f64 = 12000.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct ScopeBox {
    pub name: String,
    /// Opposite corners, lowest first.
    pub corners: [Point2; 2],
    /// How far it reaches up from the lowest level.
    pub height: f64,
}

impl Document {
    /// Every scope box, with its corners.
    pub fn scope_boxes(&self) -> Vec<(ElementId, [Point2; 2])> {
        let boxes = self.instances().filter_map(|(id, i)| match &i.shape {
            Shape::Scope(b) => Some((id, b.corners)),
            _ => None,
        });
        boxes.collect()
    }

    pub(crate) fn scope_box(&self, id: ElementId) -> Result<&ScopeBox> {
        match &self.instance(id)?.shape {
            Shape::Scope(b) => Ok(b),
            _ => Err(Error::InvalidValue(format!("{id:?} is not a scope box"))),
        }
    }

    /// How tall a scope box is.
    pub fn scope_box_height(&self, id: ElementId) -> Result<f64> {
        Ok(self.scope_box(id)?.height)
    }

    /// The scope box that a plan is cropped to, if any.
    pub fn view_scope_box(&self, view: ElementId) -> Option<ElementId> {
        let id = self.view(view).ok()?.scope_box?;
        self.scope_box(id).is_ok().then_some(id)
    }

    /// What a 3D view cut to a scope box shows: from the lowest level up.
    pub(crate) fn scope_section_box(&self, id: ElementId) -> Option<SectionBox> {
        let scope = self.scope_box(id).ok()?;
        let low = self.levels().first().and_then(|l| self.elevation(*l).ok());
        let low = low.unwrap_or_default();
        let [a, b] = scope.corners;
        Some(SectionBox {
            low: [a.x, a.y, low],
            high: [b.x, b.y, low + scope.height],
            turn: 0.0,
            off: false,
        })
    }

    /// The scope box that a grid is drawn within, if it still is one.
    pub fn grid_scope_box(&self, grid: ElementId) -> Option<ElementId> {
        let id = match &self.instance(grid).ok()?.shape {
            Shape::Grid(g) => g.scope_box?,
            _ => return None,
        };
        self.scope_box(id).is_ok().then_some(id)
    }

    /// The scope box that a 3D view is cut to, if any.
    pub fn upright_scope_box(&self, view: Option<Side>) -> Option<ElementId> {
        let id = self.own_upright(view).scope_box?;
        self.scope_box(id).is_ok().then_some(id)
    }

    /// The grids as plans draw them: only so far as their scope boxes reach.
    pub fn grids_shown(&self) -> Vec<(ElementId, Line2)> {
        let grids = self.grids().into_iter().filter_map(|(id, line)| {
            let Some(scope) = self.grid_scope_box(id) else {
                return Some((id, line));
            };
            let corners = self.scope_box(scope).ok()?.corners;
            Some((id, within(line, corners)?))
        });
        grids.collect()
    }

    /// The views cropped to a scope box.
    pub fn views_in_scope_box(&self, id: ElementId) -> Vec<ElementId> {
        let views = self.others().filter_map(|(view, r)| match r {
            Record::View(v) if v.scope_box == Some(id) => Some(view),
            _ => None,
        });
        views.collect()
    }
}

/// The part of a straight line, made as long as it needs to be, that is inside a
/// rectangle. A curve is as it is.
fn within(line: Line2, [low, high]: [Point2; 2]) -> Option<Line2> {
    if line.bulge != 0.0 {
        return Some(line);
    }
    let s = line.start;
    let d = Point2::new(line.end.x - s.x, line.end.y - s.y);
    let (mut from, mut to) = (f64::NEG_INFINITY, f64::INFINITY);
    for (d, s, low, high) in [(d.x, s.x, low.x, high.x), (d.y, s.y, low.y, high.y)] {
        if d.abs() < 1e-12 {
            if s < low || s > high {
                return None;
            }
            continue;
        }
        let (a, b) = ((low - s) / d, (high - s) / d);
        from = from.max(a.min(b));
        to = to.min(a.max(b));
    }
    let at = |t: f64| Point2::new(s.x + d.x * t, s.y + d.y * t);
    (to - from > 1e-9).then(|| Line2::new(at(from), at(to)))
}

impl Transaction<'_> {
    /// Draws a grid only within a scope box, or as far as it goes.
    pub fn set_grid_scope_box(&mut self, grid: ElementId, scope: Option<ElementId>) -> Result<()> {
        if let Some(id) = scope {
            self.scope_box(id)?;
        }
        if !matches!(self.instance(grid)?.shape, Shape::Grid(_)) {
            return Err(Error::InvalidValue(
                "only grids are drawn within scope boxes".into(),
            ));
        }
        self.update_instance(grid, |i| {
            if let Shape::Grid(g) = &mut i.shape {
                g.scope_box = scope;
            }
        })
    }

    /// Cuts a 3D view to a scope box, or lets it keep a section box of its own.
    pub fn set_upright_scope_box(
        &mut self,
        view: Option<Side>,
        scope: Option<ElementId>,
    ) -> Result<()> {
        let cut = match scope {
            Some(id) => Some(
                self.scope_section_box(id)
                    .ok_or(Error::InvalidValue("not a scope box".into()))?,
            ),
            None => self.upright(view).section_box,
        };
        self.update_upright(view, |u| {
            u.scope_box = scope;
            u.section_box = cut;
        })
    }

    /// Adds a scope box over the rectangle between two corners.
    pub fn create_scope_box(
        &mut self,
        name: Option<&str>,
        corners: [Point2; 2],
    ) -> Result<ElementId> {
        let corners = ordered(corners);
        check_crop(corners)?;
        let mut shape = Shape::Scope(ScopeBox {
            name: String::new(),
            corners,
            height: USUAL_HEIGHT,
        });
        let name = name.map_or_else(|| self.next_name(&shape), String::from);
        shape.set_name(&name);
        self.add_named(Category::ScopeBoxes, shape)
    }

    /// Moves the sides of a scope box, and so the crops of views that use it.
    pub fn set_scope_box_corners(&mut self, id: ElementId, corners: [Point2; 2]) -> Result<()> {
        let corners = ordered(corners);
        check_crop(corners)?;
        self.update_scope_box(id, |b| b.corners = corners)
    }

    pub fn set_scope_box_height(&mut self, id: ElementId, height: f64) -> Result<()> {
        if !height.is_finite() || height <= 0.0 {
            return Err(Error::InvalidValue("a scope box needs some height".into()));
        }
        self.update_scope_box(id, |b| b.height = height)
    }

    fn update_scope_box(
        &mut self,
        id: ElementId,
        change: impl FnOnce(&mut ScopeBox),
    ) -> Result<()> {
        self.scope_box(id)?;
        self.update_instance(id, |i| {
            if let Shape::Scope(b) = &mut i.shape {
                change(b);
            }
        })
    }

    /// Crops a plan to a scope box, or lets it keep a crop of its own from
    /// there on.
    pub fn set_view_scope_box(&mut self, view: ElementId, scope: Option<ElementId>) -> Result<()> {
        let corners = match scope {
            Some(id) => Some(self.scope_box(id)?.corners),
            None => None,
        };
        let kept = self.crop(view);
        self.update_view(view, |v| {
            v.scope_box = scope;
            // Without one, it stays where the box had it.
            v.crop = corners.or(kept).or(v.crop);
            v.crop_shape = None;
            v.crop_off = false;
        })
    }
}
