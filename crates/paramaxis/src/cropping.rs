//! The frame that a plan or a 3D view is cut off at, and dragging its edges.

use glam::{Vec2, Vec3};
use iced::widget::canvas::{Frame, Path, Stroke};
use iced::{Color, Point, Size, Theme};
use paramaxis_core::{CropFrame, ElementId, Point2, Upright};
use paramaxis_view::{Camera, Scene};

use crate::app::App;
use crate::dock::Panel;
use crate::elevation::Source;
use crate::viewport::View;

/// What to do with the crop of a view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cropping {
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
    let place = |[x, y, z]: [f64; 3]| scene.locate(Point2::new(x, y), z);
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
    pub fn set_crop_3d(&mut self, what: Cropping) {
        let mut upright = self.doc.upright(self.shown_3d());
        // It is only a part of the view from somewhere.
        if upright.saved.is_none() {
            upright.saved = Some(self.orientation());
        }
        self.set_crop_upright(upright, what, round(&self.view));
    }

    /// Of the elevation or section in hand.
    pub fn set_crop_side(&mut self, what: Cropping) {
        let Some(Panel::Elevation(source)) = self.active_view() else {
            return;
        };
        if let Some(elevation) = self.elevations.get(&source)
            && let Some(side) = elevation.side()
        {
            let round = elevation.round();
            self.set_crop_upright(self.doc.upright(Some(side)), what, round);
        }
    }

    fn set_crop_upright(&mut self, mut upright: Upright, what: Cropping, round: CropFrame) {
        self.notice = None;
        let name = match (what, &mut upright.crop) {
            (Cropping::Toggle, Some(crop)) => {
                crop.off = !crop.off;
                match crop.off {
                    true => "Crop View Off",
                    false => "Crop View",
                }
            }
            (Cropping::Edges, Some(crop)) => {
                crop.unseen = !crop.unseen;
                "Crop Region"
            }
            (Cropping::Edges, None) => return,
            (Cropping::Toggle | Cropping::Round, crop) => {
                let unseen = crop.is_some_and(|c| c.unseen);
                *crop = Some(CropFrame { unseen, ..round });
                "Crop View"
            }
        };
        self.change(name, |t| t.set_upright(upright));
    }

    pub fn set_crop_plan(&mut self, what: Cropping) {
        let Some(view) = self.active_plan() else {
            return;
        };
        self.notice = None;
        let stored = self.doc.stored_crop(view);
        let is_on = self.doc.crop(view).is_some();
        match what {
            Cropping::Toggle if stored.is_some() => {
                let name = if is_on { "Crop View Off" } else { "Crop View" };
                self.change(name, |t| t.set_crop_off(view, is_on));
            }
            Cropping::Toggle | Cropping::Round => {
                if let Some(round) = self.plans.get(&view).map(|p| p.built()) {
                    self.change("Crop View", |t| t.set_crop(view, Some(round)));
                }
            }
            Cropping::Edges => {
                let hidden = !self.doc.hides_crop(view);
                self.change("Crop Region", |t| t.hide_crop(view, hidden));
            }
        }
    }

    /// Keeps the crop of an elevation or section as it was dragged.
    pub fn keep_crop_side(&mut self, source: Source) {
        let Some(elevation) = self.elevations.get(&source) else {
            return;
        };
        let (Some([low, high]), Some(side)) = (elevation.frame, elevation.side()) else {
            return;
        };
        let mut upright = self.doc.upright(Some(side));
        let before = upright.crop;
        if let Some(crop) = &mut upright.crop {
            (crop.low, crop.high) = ([low.x, low.y], [high.x, high.y]);
        }
        if upright.crop != before {
            self.change("Crop Region", |t| t.set_upright(upright));
        }
    }

    /// Keeps the crop of a plan as it was dragged.
    pub fn keep_crop_plan(&mut self, view: ElementId) {
        let crop = self.plans.get(&view).and_then(|p| p.crop);
        if crop.is_some() && crop != self.doc.crop(view) {
            self.change("Crop Region", |t| t.set_crop(view, crop));
        }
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
fn handles([left, top, right, bottom]: [f32; 4], size: Size) -> [Point; 4] {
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
    nearest(on_screen(view, crop, size), at, size).map(|i| FIRST + i)
}

/// Which edge has its handle at a place: left, right, bottom or top.
pub fn nearest(crop: [f32; 4], at: Point, size: Size) -> Option<usize> {
    let away = handles(crop, size).map(|p| p.distance(at));
    let near = (0..4).filter(|i| away[*i] <= REACH);
    near.min_by(|a, b| away[*a].total_cmp(&away[*b]))
}

/// The crop of a flat view with one of its edges taken to a place.
pub fn moved([mut low, mut high]: [Point2; 2], edge: usize, to: Point2) -> [Point2; 2] {
    // The least that one can show.
    const LEAST: f64 = 100.0;
    match edge {
        0 => low.x = to.x.min(high.x - LEAST),
        1 => high.x = to.x.max(low.x + LEAST),
        2 => low.y = to.y.min(high.y - LEAST),
        _ => high.y = to.y.max(low.y + LEAST),
    }
    [low, high]
}

/// Draws a dot on each edge, the nearest to the pointer larger.
pub fn draw_handles(
    frame: &mut Frame,
    crop: [f32; 4],
    (color, rim): (Color, Color),
    near: Option<usize>,
) {
    for (i, p) in handles(crop, frame.size()).into_iter().enumerate() {
        let size = if near == Some(i) { 1.35 } else { 1.0 } * HANDLE;
        let dot = Path::circle(p, size);
        frame.fill(&dot, color);
        frame.stroke(&dot, Stroke::default().with_color(rim).with_width(1.0));
    }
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

/// Covers all of a view but what is between a left, top, right and bottom.
pub fn cover(frame: &mut Frame, [left, top, right, bottom]: [f32; 4], blank: Color) {
    let size = frame.size();
    let x = [left, right].map(|v| v.clamp(0.0, size.width));
    let y = [top, bottom].map(|v| v.clamp(0.0, size.height));
    let tall = y[1] - y[0];
    let below = Size::new(size.width, size.height - y[1]);
    for (at, size) in [
        (Point::ORIGIN, Size::new(size.width, y[0])),
        (Point::new(0.0, y[1]), below),
        (Point::new(0.0, y[0]), Size::new(x[0], tall)),
        (Point::new(x[1], y[0]), Size::new(size.width - x[1], tall)),
    ] {
        frame.fill_rectangle(at, size, blank);
    }
}

/// Covers what is outside the frame, and draws its edges.
pub fn draw(view: &View, crop: &CropFrame, frame: &mut Frame, theme: &Theme, near: Option<usize>) {
    let [left, top, right, bottom] = on_screen(view, crop, frame.size());
    let blank = theme.extended_palette().background.base.color;
    cover(frame, [left, top, right, bottom], blank);
    if crop.unseen {
        return;
    }
    let color = theme.palette().primary;
    let edges = Path::rectangle(Point::new(left, top), Size::new(right - left, bottom - top));
    frame.stroke(&edges, Stroke::default().with_color(color).with_width(1.0));
    let near = near.and_then(|side| side.checked_sub(FIRST));
    draw_handles(frame, [left, top, right, bottom], (color, blank), near);
}
