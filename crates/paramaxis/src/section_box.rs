//! The box that a 3D view can be cut down to: putting it there, and the
//! handles on its sides, and the one that turns it.

use std::f64::consts::FRAC_PI_2;

use glam::{DVec3, Vec2, Vec3};
use iced::widget::canvas::{self, Path, Stroke};
use iced::{Point, Radians, Rectangle, Renderer, Theme, Vector, mouse};
use paramaxis_core::{Category, Point2, SectionBox};
use paramaxis_view::{Camera, Ray, Scene};

use crate::app::App;
use crate::viewport::View;

/// What to do with the section box of the 3D view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Boxed {
    /// Turns it on or off, where it was before if it ever was.
    Toggle,
    /// Puts it round what is selected.
    Selection,
    /// Puts it round everything.
    All,
}

/// Room left round things, in millimetres.
const ROOM: f64 = 300.0;
/// How close the pointer has to be to a handle, and how large that is.
const REACH: f32 = 11.0;
const HANDLE: f32 = 5.0;

/// The handle that turns it, after one for each of its sides.
const TURN: usize = 6;
/// Closer than this to straight, it is taken to be meant.
const NEARLY: f64 = 0.04;

impl App {
    pub fn set_section_box(&mut self, what: Boxed) {
        self.notice = None;
        let mut upright = self.doc.upright(self.shown_3d());
        let selected = &self.view.selected;
        let what = match (what, &mut upright.section_box) {
            (Boxed::Toggle, Some(within)) => {
                within.off = !within.off;
                let name = match within.off {
                    true => "Section Box Off",
                    false => "Section Box On",
                };
                self.change(name, |t| t.set_upright(upright));
                return;
            }
            (Boxed::Toggle, None) if selected.is_empty() => Boxed::All,
            (Boxed::Toggle, None) => Boxed::Selection,
            _ => what,
        };
        if what == Boxed::Selection && selected.is_empty() {
            self.notice = Some("Select what to put the box round first.".into());
            return;
        }
        let of = (what == Boxed::Selection).then_some(&**selected);
        let found = self.view.whole.extent(of, self.squarely());
        let Some(found) = found else {
            self.notice = Some("There is nothing in 3D to put the box round.".into());
            return;
        };
        upright.section_box = Some(found.grown(ROOM));
        // A box of its own is no longer a scope box's.
        upright.scope_box = None;
        self.change("Section Box", |t| t.set_upright(upright));
        if self.notice.is_none() && what == Boxed::Selection {
            self.fit_view();
        }
    }

    /// The box there is, on or off, or else one round everything.
    pub fn usual_section_box(&self) -> Option<SectionBox> {
        let there = self.doc.upright(self.shown_3d()).section_box;
        there.or_else(|| {
            let all = self.view.whole.extent(None, self.squarely())?;
            Some(all.grown(ROOM))
        })
    }

    /// Keeps the box as it was dragged.
    pub fn keep_section_box(&mut self) {
        let mut upright = self.doc.upright(self.shown_3d());
        if upright.section_box != self.view.section_box {
            upright.section_box = self.view.section_box;
            upright.scope_box = None;
            self.change("Section Box", |t| t.set_upright(upright));
        }
    }

    /// How far round a box is that lies along the walls: those selected, or
    /// else the longest there is.
    pub fn squarely(&self) -> f64 {
        let walls = || self.model.walls().iter();
        let line = |shape: &paramaxis_core::WallShape| shape.geometry.location_line;
        let chosen = walls().filter(|(id, _)| self.view.selected.contains(*id));
        let longest = |all: &mut dyn Iterator<Item = paramaxis_core::Line2>| {
            all.max_by(|a, b| a.length().total_cmp(&b.length()))
        };
        let found = longest(&mut chosen.map(|(_, w)| line(w)))
            .or_else(|| longest(&mut walls().map(|(_, w)| line(w))));
        let Some((x, y)) = found.map(|l| l.direction_at(0.0)) else {
            return 0.0;
        };
        let turn = y.atan2(x).rem_euclid(FRAC_PI_2);
        // A hair off is meant to be straight.
        match turn.min(FRAC_PI_2 - turn) < 1e-6 {
            true => 0.0,
            false => turn,
        }
    }

    /// Whether there are walls or anything else to put a box round.
    pub fn can_box(&self) -> bool {
        let selected = self.view.selected.iter();
        let mut kinds = selected.filter_map(|id| self.doc.category(*id).ok());
        kinds.any(|c| c.kind() == paramaxis_core::CategoryKind::Model && c != Category::Rooms)
    }
}

fn locate(scene: &Scene, of: &SectionBox, at: [f64; 3]) -> Vec3 {
    let [x, y, z] = of.place(at);
    scene.locate(Point2::new(x, y), z)
}

/// The middle of one side of a box: low and high along each axis in turn.
fn middle(of: &SectionBox, side: usize) -> [f64; 3] {
    let mut at = std::array::from_fn(|i| (of.low[i] + of.high[i]) / 2.0);
    at[side / 2] = [of.low, of.high][side % 2][side / 2];
    at
}

/// Where a handle is: in the middle of its side, or for turning at a corner
/// of the top.
fn handle(of: &SectionBox, which: usize) -> [f64; 3] {
    match which {
        TURN => of.high,
        side => middle(of, side),
    }
}

/// The box after one of its handles has been dragged to where a ray goes, if
/// that can be told. Turned nearly along the walls or the plan, it is exactly
/// so, and otherwise by whole degrees.
pub fn changed(view: &View, of: &SectionBox, which: usize, ray: Ray) -> Option<SectionBox> {
    if which == TURN {
        let turn = turned(&view.scene, of, ray)?;
        let eighth = FRAC_PI_2 / 2.0;
        let straight = [0.0, view.square].map(|from| {
            let steps = ((turn - from) / eighth).round();
            from + steps * eighth
        });
        let near = straight.into_iter().find(|s| (s - turn).abs() < NEARLY);
        let turn = near.unwrap_or_else(|| turn.to_degrees().round().to_radians());
        return Some(of.resized(of.size(), of.low[2], turn));
    }
    let to = dragged(&view.scene, of, which, ray)?;
    let mut made = *of;
    let end = match which % 2 {
        0 => &mut made.low,
        _ => &mut made.high,
    };
    end[which / 2] = to;
    Some(made)
}

/// How far round it is with its corner towards where a ray meets its top.
fn turned(scene: &Scene, of: &SectionBox, ray: Ray) -> Option<f64> {
    let middle = std::array::from_fn(|i| (of.low[i] + of.high[i]) / 2.0);
    let [x, y, _] = of.place(middle);
    let middle = scene.locate(Point2::new(x, y), of.high[2]);
    // Seen edge on, it would spin.
    if ray.direction.z.abs() < 0.02 {
        return None;
    }
    let along = (middle.z - ray.origin.z) / ray.direction.z;
    let way = ray.origin + ray.direction * along - middle;
    if along <= 0.0 || way.truncate().length() < 0.05 {
        return None;
    }
    let [width, depth, _] = of.size();
    Some(f64::from(way.y).atan2(f64::from(way.x)) - depth.atan2(width))
}

/// How far along its axis a side has been dragged to, if that can be told
/// from where the pointer is.
fn dragged(scene: &Scene, of: &SectionBox, side: usize, ray: Ray) -> Option<f64> {
    let axis = DVec3::from_array(of.axes()[side / 2]).as_vec3();
    let start = middle(of, side);
    let from = locate(scene, of, start) - ray.origin;
    let slant = axis.dot(ray.direction);
    let spread = 1.0 - slant * slant;
    // Seen end on, it would fly off.
    if spread < 0.01 {
        return None;
    }
    let along = (from.dot(ray.direction) * slant - from.dot(axis)) / spread;
    let at = start[side / 2] + f64::from(along) * 1000.0;
    let (low, high) = (of.low[side / 2], of.high[side / 2]);
    at.is_finite().then_some(match side % 2 {
        0 => at.min(high - SectionBox::LEAST),
        _ => at.max(low + SectionBox::LEAST),
    })
}

/// Where something is seen in a view of some size.
fn seen(camera: &Camera, p: Vec3, size: iced::Size) -> Option<Point> {
    let at = camera.see(p, size.width / size.height)?;
    let at = (at + Vec2::ONE) / 2.0;
    Some(Point::new(at.x * size.width, (1.0 - at.y) * size.height))
}

/// Which handle is at a place in a view: that of a side, or for turning.
pub fn handle_at(view: &View, at: Point, size: iced::Size) -> Option<usize> {
    let of = view.section_box.as_ref()?;
    let away = |side: usize| {
        let p = locate(&view.scene, of, handle(of, side));
        let away = seen(&view.camera, p, size)?.distance(at);
        (away <= REACH).then_some((away, side))
    };
    let found = (0..=TURN).filter_map(away);
    let nearest = found.min_by(|a, b| a.0.total_cmp(&b.0));
    nearest.map(|(_, side)| side)
}

/// Draws the box, the crop and their handles over the view.
pub struct Overlay<'a>(pub &'a View);

impl<Message> canvas::Program<Message> for Overlay<'_> {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let view = self.0;
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let near = cursor.position_in(bounds);
        let near = near.and_then(|p| view.handle_at(p, bounds.size()));
        let crop = |frame: &mut canvas::Frame| {
            if let Some(crop) = &view.crop {
                crate::cropping::draw(view, crop, frame, theme, near);
            }
        };
        if let Some(carried) = &view.carried {
            carried.draw(view, &mut frame);
        }
        if let Some(grid) = &view.plane_grid {
            let at = |(p, z): &(Point2, f64)| {
                seen(&view.camera, view.scene.locate(*p, *z), bounds.size())
            };
            let color = theme.palette().primary;
            for (i, [a, b]) in grid.iter().enumerate() {
                let (Some(a), Some(b)) = (at(a), at(b)) else {
                    continue;
                };
                // The edges stronger than the lines between.
                let alpha = if i < 4 { 0.8 } else { 0.25 };
                let stroke = Stroke::default()
                    .with_color(color.scale_alpha(alpha))
                    .with_width(1.0);
                frame.stroke(&Path::line(a, b), stroke);
            }
        }
        if let Some(sketch) = &view.sketch {
            let at = |(p, z): &(Point2, f64)| {
                seen(&view.camera, view.scene.locate(*p, *z), bounds.size())
            };
            let points: Vec<_> = sketch.iter().filter_map(at).collect();
            let stroke = Stroke::default()
                .with_color(theme.palette().primary)
                .with_width(2.0);
            for pair in points.windows(2) {
                frame.stroke(&Path::line(pair[0], pair[1]), stroke);
            }
        }
        let Some(of) = &view.section_box else {
            crop(&mut frame);
            return vec![frame.into_geometry()];
        };
        let color = theme.palette().primary;
        let at = |p: [f64; 3]| seen(&view.camera, locate(&view.scene, of, p), bounds.size());
        let corner = |i: usize| std::array::from_fn(|a| [of.low, of.high][i >> a & 1][a]);
        for from in 0..8 {
            for axis in 0..3 {
                let to = from | 1 << axis;
                if to != from
                    && let (Some(a), Some(b)) = (at(corner(from)), at(corner(to)))
                {
                    let stroke = Stroke::default()
                        .with_color(color.scale_alpha(0.55))
                        .with_width(1.0);
                    frame.stroke(&Path::line(a, b), stroke);
                }
            }
        }
        for side in 0..6 {
            let place = middle(of, side);
            let Some(p) = at(place) else {
                continue;
            };
            // Arrows point the way it can be dragged.
            let mut beyond = place;
            let reach = view.camera.parts().1;
            beyond[side / 2] += f64::from(reach) * 10.0;
            let way = at(beyond).map_or(Vector::ZERO, |q| q - p);
            let length = way.x.hypot(way.y);
            let size = if near == Some(side) { 1.35 } else { 1.0 } * HANDLE;
            if length < 1.0 {
                frame.fill(&Path::circle(p, size), color);
                continue;
            }
            let way = way * (1.0 / length);
            let across = Vector::new(-way.y, way.x);
            for sign in [1.0, -1.0] {
                let arrow = Path::new(|b| {
                    let foot = p + way * (sign * 2.0);
                    b.move_to(foot + way * (sign * size * 1.8));
                    b.line_to(foot + across * size);
                    b.line_to(foot + across * -size);
                    b.close();
                });
                frame.fill(&arrow, color);
                let rim = theme.palette().background;
                frame.stroke(&arrow, Stroke::default().with_color(rim).with_width(1.0));
            }
        }
        if let Some(p) = at(handle(of, TURN)) {
            let size = if near == Some(TURN) { 1.35 } else { 1.0 } * HANDLE;
            let rim = theme.palette().background;
            frame.fill(&Path::circle(p, size * 1.9), rim);
            // Most of the way round, with an arrow at the end.
            let radius = size * 1.3;
            let round = Path::new(|b| {
                b.arc(canvas::path::Arc {
                    center: p,
                    radius,
                    start_angle: Radians(0.6),
                    end_angle: Radians(5.4),
                });
            });
            let line = Stroke::default().with_color(color).with_width(2.0);
            frame.stroke(&round, line);
            let (sin, cos) = 5.4_f32.sin_cos();
            let end = p + Vector::new(cos, sin) * radius;
            let (out, on) = (Vector::new(cos, sin), Vector::new(-sin, cos));
            let arrow = Path::new(|b| {
                b.move_to(end + on * (size * 0.9));
                b.line_to(end + out * (size * 0.8) - on * (size * 0.2));
                b.line_to(end - out * (size * 0.8) - on * (size * 0.2));
                b.close();
            });
            frame.fill(&arrow, color);
        }
        crop(&mut frame);
        vec![frame.into_geometry()]
    }
}
