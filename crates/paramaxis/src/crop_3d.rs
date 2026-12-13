//! The frame that a 3D view is cut off at, and dragging its edges.

use glam::{Vec2, Vec3};
use iced::widget::canvas::{Frame, Path, Stroke};
use iced::{Point, Size, Theme, Vector};
use paramaxis_core::{CropFrame, ElementId};
use paramaxis_view::{Camera, Scene};

use crate::app::App;
use crate::viewport::View;

/// What to do with the crop of the 3D view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Crop3d {
    /// Turns it on or off, where it was before if it ever was.
    Toggle,
    /// Shows its edges, or leaves them out.
    Edges,
    /// Puts it round all that is in sight.
    Round,
}

/// The first of its handles, after those of the section box: left, right,
/// bottom and top.
pub const FIRST: usize = 7;
/// How close the pointer has to be to a handle, and how large that is.
const REACH: f32 = 11.0;
const HANDLE: f32 = 5.0;
/// How near the edge of a view a handle can be.
const INSIDE: f32 = 10.0;
/// No frame goes further out than this.
const FURTHEST: f64 = 20.0;

/// The corners of the box round something.
fn corners(scene: &Scene, of: Option<ElementId>) -> Option<Vec<Vec3>> {
    let only = of.map(|id| [id].into());
    let found = scene.extent(only.as_ref(), 0.0)?;
    let corner = |i: usize| std::array::from_fn(|a| [found.low, found.high][i >> a & 1][a]);
    let place = |[x, y, z]: [f64; 3]| scene.locate(paramaxis_core::Point2::new(x, y), z);
    Some((0..8).map(corner).map(place).collect())
}

/// How far across and up something is seen. `None` if it goes behind the eye.
fn bearings(camera: &Camera, places: &[Vec3]) -> Option<(Vec2, Vec2)> {
    let seen: Option<Vec<_>> = places.iter().map(|p| camera.bearing(*p)).collect();
    let seen = seen.filter(|s| !s.is_empty())?;
    let low = seen.iter().copied().reduce(Vec2::min)?;
    Some((low, seen.into_iter().reduce(Vec2::max)?))
}

/// Whether any of something could be inside a frame.
pub fn could_see(camera: &Camera, scene: &Scene, crop: &CropFrame, id: ElementId) -> bool {
    let Some(places) = corners(scene, Some(id)) else {
        return false;
    };
    bearings(camera, &places).is_none_or(|(low, high)| {
        (0..2).all(|i| f64::from(low[i]) <= crop.high[i] && f64::from(high[i]) >= crop.low[i])
    })
}

/// A frame with a little room round all there is, or the middle of the view if
/// that surrounds the eye.
fn round(view: &View) -> CropFrame {
    let found = corners(&view.scene, None).and_then(|all| bearings(&view.camera, &all));
    let (low, high) = match found {
        Some((low, high)) if (high - low).min_element() > 0.0 => {
            let room = Vec2::splat((high - low).max_element() * 0.05);
            (low - room, high + room)
        }
        _ => {
            let half = view.camera.spread(1.0) * 0.8;
            (-half, half)
        }
    };
    let least = Vec2::splat(CropFrame::LEAST as f32);
    let further = FURTHEST as f32;
    let low = low.clamp(Vec2::splat(-further), Vec2::splat(further) - least);
    let high = high.clamp(low + least, Vec2::splat(further));
    CropFrame {
        low: low.as_dvec2().to_array(),
        high: high.as_dvec2().to_array(),
        off: false,
        unseen: false,
    }
}

impl App {
    pub fn set_crop_3d(&mut self, what: Crop3d) {
        self.notice = None;
        let mut upright = self.doc.upright(self.shown_3d());
        let name = match (what, &mut upright.crop) {
            (Crop3d::Toggle, Some(crop)) => {
                crop.off = !crop.off;
                match crop.off {
                    true => "Crop View Off",
                    false => "Crop View",
                }
            }
            (Crop3d::Edges, Some(crop)) => {
                crop.unseen = !crop.unseen;
                "Crop Region"
            }
            (Crop3d::Edges, None) => return,
            (Crop3d::Toggle | Crop3d::Round, crop) => {
                let unseen = crop.is_some_and(|c| c.unseen);
                *crop = Some(CropFrame {
                    unseen,
                    ..round(&self.view)
                });
                "Crop View"
            }
        };
        // It is only a part of the view from somewhere.
        if upright.saved.is_none() {
            upright.saved = Some(self.orientation());
        }
        self.change(name, |t| t.set_upright(upright));
    }

    /// Keeps the frame as it was dragged.
    pub fn keep_crop_3d(&mut self) {
        let mut upright = self.doc.upright(self.shown_3d());
        if self.view.crop.is_some() && upright.cropped_to() != self.view.crop {
            upright.crop = self.view.crop;
            self.change("Crop Region", |t| t.set_upright(upright));
        }
    }
}

/// Where the frame is in a view of some size: left, top, right and bottom.
fn on_screen(view: &View, crop: &CropFrame, size: Size) -> [f32; 4] {
    let spread = view.camera.spread(size.width / size.height);
    let across = |v: f64| (v as f32 / spread.x + 1.0) / 2.0 * size.width;
    let down = |v: f64| (1.0 - v as f32 / spread.y) / 2.0 * size.height;
    [
        across(crop.low[0]),
        down(crop.high[1]),
        across(crop.high[0]),
        down(crop.low[1]),
    ]
}

/// Where each handle is, always in sight: left, right, bottom and top.
fn handles(view: &View, crop: &CropFrame, size: Size) -> [Point; 4] {
    let [left, top, right, bottom] = on_screen(view, crop, size);
    let inside = |v: f32, whole: f32| v.clamp(INSIDE, (whole - INSIDE).max(INSIDE));
    let x = |v| inside(v, size.width);
    let y = |v| inside(v, size.height);
    let middle = ((x(left) + x(right)) / 2.0, (y(top) + y(bottom)) / 2.0);
    [
        Point::new(x(left), middle.1),
        Point::new(x(right), middle.1),
        Point::new(middle.0, y(bottom)),
        Point::new(middle.0, y(top)),
    ]
}

/// Which handle is at a place in a view.
pub fn handle_at(view: &View, at: Point, size: Size) -> Option<usize> {
    let crop = view.crop.as_ref().filter(|c| !c.unseen)?;
    let away = handles(view, crop, size).map(|p| p.distance(at));
    let near = (0..4).filter(|i| away[*i] <= REACH);
    let nearest = near.min_by(|a, b| away[*a].total_cmp(&away[*b]));
    nearest.map(|i| FIRST + i)
}

/// The frame with one of its handles dragged to a place in the view.
pub fn changed(view: &View, side: usize, at: Vec2, aspect: f32) -> Option<CropFrame> {
    let mut crop = view.crop?;
    let side = side.checked_sub(FIRST).filter(|s| *s < 4)?;
    let to = (at * view.camera.spread(aspect)).as_dvec2()[side / 2];
    let to = to.clamp(-FURTHEST, FURTHEST);
    let axis = side / 2;
    match side % 2 {
        0 => crop.low[axis] = to.min(crop.high[axis] - CropFrame::LEAST),
        _ => crop.high[axis] = to.max(crop.low[axis] + CropFrame::LEAST),
    }
    Some(crop)
}

/// Whether a place in a view has not been cut off.
pub fn keeps(view: &View, at: Vec2, aspect: f32) -> bool {
    let at = (at * view.camera.spread(aspect)).as_dvec2().to_array();
    view.crop.is_none_or(|crop| crop.holds(at))
}

/// Covers what is outside the frame, and draws its edges.
pub fn draw(view: &View, crop: &CropFrame, frame: &mut Frame, theme: &Theme, near: Option<usize>) {
    let size = frame.size();
    let [left, top, right, bottom] = on_screen(view, crop, size);
    let x = [left, right].map(|v| v.clamp(0.0, size.width));
    let y = [top, bottom].map(|v| v.clamp(0.0, size.height));
    let blank = theme.extended_palette().background.base.color;
    let tall = y[1] - y[0];
    for (at, size) in [
        (Point::ORIGIN, Size::new(size.width, y[0])),
        (
            Point::new(0.0, y[1]),
            Size::new(size.width, size.height - y[1]),
        ),
        (Point::new(0.0, y[0]), Size::new(x[0], tall)),
        (Point::new(x[1], y[0]), Size::new(size.width - x[1], tall)),
    ] {
        frame.fill_rectangle(at, size, blank);
    }
    if crop.unseen {
        return;
    }
    let color = theme.palette().primary;
    let edges = Path::rectangle(Point::new(left, top), Size::new(right - left, bottom - top));
    frame.stroke(&edges, Stroke::default().with_color(color).with_width(1.0));
    for (i, p) in handles(view, crop, size).into_iter().enumerate() {
        let size = if near == Some(FIRST + i) { 1.35 } else { 1.0 } * HANDLE;
        let dot = Path::circle(p + Vector::ZERO, size);
        frame.fill(&dot, color);
        let rim = Stroke::default().with_color(blank).with_width(1.0);
        frame.stroke(&dot, rim);
    }
}
