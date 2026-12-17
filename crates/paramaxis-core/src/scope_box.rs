//! Scope boxes: named rectangles in plan that the views using them are
//! cropped to, so that many views can be cropped alike and moved together.

use serde::{Deserialize, Serialize};

use crate::model::{Record, Shape};
use crate::view::{check_crop, ordered};
use crate::{Category, Document, ElementId, Error, Point2, Result, Transaction};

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

    /// The views cropped to a scope box.
    pub fn views_in_scope_box(&self, id: ElementId) -> Vec<ElementId> {
        let views = self.others().filter_map(|(view, r)| match r {
            Record::View(v) if v.scope_box == Some(id) => Some(view),
            _ => None,
        });
        views.collect()
    }
}

impl Transaction<'_> {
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
