//! Crops with other outlines than an upright rectangle. A view keeps the
//! rectangle round one as its crop, and the outline beside it.

use crate::transaction::Transaction;
use crate::{Document, ElementId, Error, Loop, Point2, Result, Side, Upright};

/// How many corners the outline of a crop can have.
pub const MOST_CROP_CORNERS: usize = 64;

/// The lowest and highest corners of an outline.
pub fn box_of(points: &[Point2]) -> [Point2; 2] {
    let far = f64::INFINITY;
    let start = [Point2::new(far, far), Point2::new(-far, -far)];
    points.iter().fold(start, |[a, b], q| {
        [
            Point2::new(a.x.min(q.x), a.y.min(q.y)),
            Point2::new(b.x.max(q.x), b.y.max(q.y)),
        ]
    })
}

/// An outline that has been made to fit between two other corners.
pub fn stretched(shape: &[Point2], [low, high]: [Point2; 2]) -> Loop {
    let [a, b] = box_of(shape);
    let along = |v: f64, (a, b): (f64, f64), (low, high): (f64, f64)| {
        // To the very edge, which the sum can just miss.
        match v == b {
            true => high,
            false => low + (v - a) / (b - a).max(1e-9) * (high - low),
        }
    };
    let moved = |q: &Point2| {
        Point2::new(
            along(q.x, (a.x, b.x), (low.x, high.x)),
            along(q.y, (a.y, b.y), (low.y, high.y)),
        )
    };
    shape.iter().map(moved).collect()
}

/// Checks an outline against the crop that goes with it.
pub(crate) fn check_shape(shape: &Loop, crop: Option<[Point2; 2]>) -> Result<()> {
    if shape.len() > MOST_CROP_CORNERS {
        let why = format!("the outline of a crop has {MOST_CROP_CORNERS} corners at most");
        return Err(Error::InvalidValue(why));
    }
    crate::slab::check_loops(std::slice::from_ref(shape))?;
    let near = |a: Point2, b: Point2| (a.x - b.x).abs() < 0.01 && (a.y - b.y).abs() < 0.01;
    let [low, high] = box_of(shape);
    match crop {
        Some([a, b]) if near(a, low) && near(b, high) => Ok(()),
        _ => Err(Error::InvalidValue(
            "the outline of a crop does not fit it".into(),
        )),
    }
}

impl Upright {
    /// The outline that it is cut off at, if that is on and no rectangle.
    pub fn cropped_shape(&self) -> Option<&Loop> {
        self.cropped_to().and(self.crop_shape.as_ref())
    }

    /// Whether a place across and up is not cut off.
    pub fn keeps(&self, at: [f64; 2]) -> bool {
        let shape = self.cropped_shape();
        self.cropped_to().is_none_or(|crop| crop.holds(at))
            && shape.is_none_or(|s| crate::slab::contains(s, Point2::new(at[0], at[1])))
    }

    /// Changes how far the crop goes, with any outline that it has made to fit.
    pub fn stretch_crop(&mut self, [low, high]: [Point2; 2]) {
        if let Some(crop) = &mut self.crop {
            (crop.low, crop.high) = ([low.x, low.y], [high.x, high.y]);
            self.crop_shape = self.crop_shape.take().map(|s| stretched(&s, [low, high]));
        }
    }

    /// Gives the crop another outline, with the rectangle round that.
    pub fn shape_crop(&mut self, shape: Loop) {
        let [low, high] = box_of(&shape);
        let unseen = self.crop.is_some_and(|c| c.unseen);
        self.crop = Some(crate::CropFrame {
            low: [low.x, low.y],
            high: [high.x, high.y],
            off: false,
            unseen,
        });
        self.crop_shape = Some(shape);
    }
}

impl Document {
    /// The outline of the only part that a plan shows, if it is cropped to
    /// something other than a rectangle.
    pub fn crop_shape(&self, view: ElementId) -> Option<&Loop> {
        self.crop(view)?;
        self.stored_crop_shape(view)
    }

    /// The same whether or not it is on now.
    pub fn stored_crop_shape(&self, view: ElementId) -> Option<&Loop> {
        self.view(view).ok()?.crop_shape.as_ref()
    }

    /// Whether a place is not cut off in a plan.
    pub(crate) fn crop_holds(&self, view: ElementId, at: Point2) -> bool {
        let inside = |[low, high]: [Point2; 2]| {
            (low.x..=high.x).contains(&at.x) && (low.y..=high.y).contains(&at.y)
        };
        self.crop(view).is_none_or(inside)
            && self
                .crop_shape(view)
                .is_none_or(|s| crate::slab::contains(s, at))
    }
}

impl Transaction<'_> {
    /// Has a plan show only what is inside an outline.
    pub fn set_crop_shape(&mut self, view: ElementId, shape: Loop) -> Result<()> {
        let crop = Some(box_of(&shape));
        check_shape(&shape, crop)?;
        self.set_crop(view, crop)?;
        self.update_view(view, |v| v.crop_shape = Some(shape))
    }

    /// Changes how far the crop of a plan goes, with any outline that it has
    /// made to fit.
    pub fn stretch_crop(&mut self, view: ElementId, corners: [Point2; 2]) -> Result<()> {
        let shape = self.stored_crop_shape(view).cloned();
        self.set_crop(view, Some(corners))?;
        match shape {
            Some(shape) => {
                let [a, b] = corners;
                let shape = stretched(&shape, box_of(&[a, b]));
                self.set_crop_shape(view, shape)
            }
            None => Ok(()),
        }
    }

    /// Has an elevation or section show only what is inside an outline, across
    /// and up.
    pub fn set_side_crop_shape(&mut self, side: Side, shape: Loop) -> Result<()> {
        check_shape(&shape, Some(box_of(&shape)))?;
        let mut upright = self.upright(Some(side));
        upright.shape_crop(shape);
        self.set_upright(upright)
    }
}
