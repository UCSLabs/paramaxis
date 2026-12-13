//! Getting about in views: zooming to a box, and going back to how a view was
//! looked at before.

use std::time::{Duration, Instant};

use glam::Vec2;
use iced::widget::canvas::{self, Event, Frame, LineDash, Path, Stroke};
use iced::{Element, Fill, Point, Rectangle, Renderer, Size, Theme, mouse};
use paramaxis_view::Camera;

use crate::app::{App, Message};
use crate::dock::Panel;
use crate::plan::{self, Transform};
use crate::views_3d::panel_of;
use crate::{elevation, sheet, viewport};

/// Moves that follow each other sooner than this are gone back on together.
const PAUSE: Duration = Duration::from_millis(600);
/// How many times a view can be gone back in.
const KEPT: usize = 50;
/// A smaller box than this, in pixels, is a slip.
const LEAST: f32 = 6.0;

/// How a view is looked at.
#[derive(Debug, Clone, Copy)]
pub enum Look {
    /// `None` if it shows everything by itself.
    Flat(Option<Transform>),
    /// The same is said by the flag here.
    Round(Camera, bool),
}

/// How one view was looked at before, and after if that was gone back on.
#[derive(Debug, Default)]
pub struct Trail {
    past: Vec<Look>,
    future: Vec<Look>,
    last: Option<Instant>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zoom {
    /// Waits for a box to be drawn.
    Region,
    /// Twice as much.
    Out,
    Previous,
    Next,
}

impl App {
    /// The view or sheet that zooming is about.
    fn zoomable(&self) -> Option<Panel> {
        let sheet = self.sheet_in_hand().map(Panel::Sheet);
        sheet.or_else(|| self.active_view())
    }

    fn look_of(&self, panel: Panel) -> Option<Look> {
        Some(match panel {
            Panel::Plan(id) => Look::Flat(self.plans.get(&id)?.looked_at()),
            Panel::Elevation(source) => Look::Flat(self.elevations.get(&source)?.looked_at()),
            Panel::Sheet(id) => Look::Flat(self.sheets.get(&id)?.looked_at()),
            _ if panel == self.panel_3d() => Look::Round(self.view.camera, self.auto_fit),
            _ => return None,
        })
    }

    fn look_so(&mut self, panel: Panel, look: Look) {
        match (panel, look) {
            (Panel::Plan(id), Look::Flat(to)) => {
                if let Some(plan) = self.plans.get_mut(&id) {
                    plan.set_view(to);
                }
            }
            (Panel::Elevation(source), Look::Flat(to)) => {
                if let Some(elevation) = self.elevations.get_mut(&source) {
                    elevation.set_view(to);
                }
            }
            (Panel::Sheet(id), Look::Flat(to)) => {
                if let Some(sheet) = self.sheets.get_mut(&id) {
                    sheet.set_view(to);
                }
            }
            (_, Look::Round(camera, fits)) if panel == self.panel_3d() => {
                self.view.camera = camera;
                self.auto_fit = fits;
                self.fit_again();
            }
            _ => {}
        }
    }

    /// Puts a place in the middle of a flat view, as large as it was.
    pub fn centre_on(&mut self, panel: Panel, place: paramaxis_core::Point2) {
        self.remember_look(panel, false);
        if let Some(now) = self.transform_of(panel, None) {
            self.look_so(panel, Look::Flat(Some(now.centred_on(place))));
        }
    }

    /// Notes how a view is looked at now, if a message is about to change that.
    pub fn note_look(&mut self, message: &Message) {
        let panel = match message {
            Message::Plan(id, plan::Message::ViewChanged(_)) => Panel::Plan(*id),
            Message::Elevation(source, elevation::Message::ViewChanged(_)) => {
                Panel::Elevation(*source)
            }
            Message::Sheet(id, sheet::Message::ViewChanged(_)) => Panel::Sheet(*id),
            Message::View(
                viewport::Message::Orbit(_)
                | viewport::Message::Pan(..)
                | viewport::Message::Zoom { .. },
            ) => self.panel_3d(),
            _ => return,
        };
        self.remember_look(panel, true);
    }

    /// The same for one view. Small moves are taken with those just before.
    pub fn remember_look(&mut self, panel: Panel, is_small: bool) {
        let Some(look) = self.look_of(panel) else {
            return;
        };
        let trail = self.looks.entry(panel).or_default();
        let now = Instant::now();
        let goes_on = trail.last.is_some_and(|last| now - last < PAUSE);
        trail.last = is_small.then_some(now);
        if is_small && goes_on {
            return;
        }
        trail.past.push(look);
        if trail.past.len() > KEPT {
            trail.past.remove(0);
        }
        trail.future.clear();
    }

    /// Notes how everything is looked at, before all of it changes.
    pub fn remember_looks(&mut self) {
        for panel in self.dock.visible() {
            self.remember_look(panel, false);
        }
    }

    /// Whether there is a look to go back to in a view, and on to.
    pub fn can_travel(&self, panel: Panel) -> (bool, bool) {
        let trail = self.looks.get(&panel);
        trail.map_or((false, false), |t| {
            (!t.past.is_empty(), !t.future.is_empty())
        })
    }

    fn travel_look(&mut self, back: bool) {
        let found = self.zoomable().and_then(|panel| {
            let now = self.look_of(panel)?;
            let trail = self.looks.get_mut(&panel)?;
            let (from, to) = match back {
                true => (&mut trail.past, &mut trail.future),
                false => (&mut trail.future, &mut trail.past),
            };
            let look = from.pop()?;
            to.push(now);
            trail.last = None;
            Some((panel, look))
        });
        match found {
            Some((panel, look)) => self.look_so(panel, look),
            None => {
                let way = if back { "back" } else { "on" };
                self.notice = Some(format!("This view has nothing to go {way} to."));
            }
        }
    }

    pub fn zoom(&mut self, zoom: Zoom) {
        match zoom {
            Zoom::Region => {
                self.zooming = true;
                self.notice = Some("Draw a box round what to zoom to. Esc gives up.".into());
            }
            Zoom::Previous => self.travel_look(true),
            Zoom::Next => self.travel_look(false),
            Zoom::Out => {
                let Some(panel) = self.zoomable() else {
                    return;
                };
                self.remember_look(panel, false);
                let flat = self.transform_of(panel, None).map(|t| t.widened(2.0));
                if let Some(flat) = flat {
                    self.look_so(panel, Look::Flat(Some(flat)));
                } else if panel == self.panel_3d() {
                    self.auto_fit = false;
                    self.view.camera.zoom(2.0, Vec2::ZERO, 1.0);
                }
            }
        }
    }

    /// How a flat view is looked at in a pane of some size, or the last one
    /// that it was drawn in.
    fn transform_of(&self, panel: Panel, size: Option<Size>) -> Option<Transform> {
        match panel {
            Panel::Plan(id) => {
                let plan = self.plans.get(&id)?;
                Some(plan.transform(size.unwrap_or(plan.seen.get())))
            }
            Panel::Elevation(source) => {
                let elevation = self.elevations.get(&source)?;
                Some(elevation.transform(size.unwrap_or(elevation.seen.get())))
            }
            Panel::Sheet(id) => {
                let sheet = self.sheets.get(&id)?;
                Some(sheet.transform(size.unwrap_or(sheet.seen.get())))
            }
            _ => None,
        }
    }

    /// Has a box that was drawn over a view fill it.
    pub fn zoom_to(&mut self, panel: Panel, [a, b]: [Point; 2], size: Size) {
        self.zooming = false;
        self.notice = None;
        if let Panel::View | Panel::Saved(_) = panel {
            self.show_3d(crate::views_3d::view_of(panel).flatten());
        }
        let (wide, high) = ((a.x - b.x).abs(), (a.y - b.y).abs());
        if wide.max(high) < LEAST {
            return;
        }
        self.remember_look(panel, false);
        if let Some(flat) = self.transform_of(panel, Some(size)) {
            let corners = [a, b].map(|p| flat.to_model(p, size));
            let to = Transform::fit(&corners, size);
            self.look_so(panel, Look::Flat(Some(to)));
        } else if panel == panel_of(self.saved_view) {
            let (middle, whole) = (
                Vec2::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0),
                Vec2::new(size.width, size.height),
            );
            self.auto_fit = false;
            let factor = (wide / size.width).max(high / size.height);
            self.view.camera.pan(whole / 2.0 - middle, whole);
            self.view
                .camera
                .zoom(factor, Vec2::ZERO, size.width / size.height);
        }
    }
}

/// Takes the pointer over a view until a box has been drawn on it.
struct Lasso(Panel);

/// Something to draw a box on, to go over a view.
pub fn over<'a>(panel: Panel) -> Element<'a, Message> {
    let over = iced::widget::canvas(Lasso(panel));
    over.width(Fill).height(Fill).into()
}

impl canvas::Program<Message> for Lasso {
    /// Where the button went down.
    type State = Option<Point>;

    fn update(
        &self,
        state: &mut Self::State,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                *state = Some(cursor.position_in(bounds)?);
                Some(canvas::Action::capture())
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let from = state.take()?;
                let to = cursor.position_from(bounds.position())?;
                // No more than there is of the view.
                let to = Point::new(
                    to.x.clamp(0.0, bounds.width),
                    to.y.clamp(0.0, bounds.height),
                );
                let message = Message::ZoomTo(self.0, [from, to], bounds.size());
                Some(canvas::Action::publish(message).and_capture())
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) if state.is_some() => {
                Some(canvas::Action::request_redraw())
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        state: &Self::State,
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        if let (Some(from), Some(to)) = (*state, cursor.position_from(bounds.position())) {
            let color = theme.palette().primary;
            let corner = Point::new(from.x.min(to.x), from.y.min(to.y));
            let size = Size::new((from.x - to.x).abs(), (from.y - to.y).abs());
            frame.fill_rectangle(corner, size, color.scale_alpha(0.08));
            let dashes = Stroke {
                line_dash: LineDash {
                    segments: &[6.0, 4.0],
                    offset: 0,
                },
                ..Stroke::default().with_color(color).with_width(1.0)
            };
            frame.stroke(&Path::rectangle(corner, size), dashes);
        }
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        _state: &Self::State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        match cursor.is_over(bounds) {
            true => mouse::Interaction::ZoomIn,
            false => mouse::Interaction::default(),
        }
    }
}
