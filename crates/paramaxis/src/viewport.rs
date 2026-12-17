//! Hosts the 3D view in an iced shader widget and turns pointer input into camera moves.

use std::collections::BTreeSet;
use std::sync::Arc;

use glam::{Vec2, Vec3};
use iced::widget::shader::{self, Viewport};
use iced::{Element, Event, Fill, Point, Rectangle, keyboard, mouse, wgpu};
use paramaxis_core::{CropFrame, DetailLevel, ElementId, Pens, SectionBox, Sight, VisualStyle};
use paramaxis_view::{Camera, Frame, Lines, Projection, Renderer, Scene, Sunlight};

use crate::carrying::{Carried, Pull};
use crate::elevation::DRAG_THRESHOLD;
use crate::menu::Drag;
use crate::plan::Choice;
use crate::{cropping, section_box};

#[derive(Debug, Clone)]
pub enum Message {
    Orbit(Vec2),
    Pan(Vec2, Vec2),
    Zoom {
        factor: f32,
        at: Vec2,
        aspect: f32,
    },
    Pick {
        at: Vec2,
        aspect: f32,
        choice: Choice,
    },
    /// A right click, given as for a pick and as a place in the window.
    Menu {
        at: Vec2,
        aspect: f32,
        window: Point,
    },
    /// Drags a handle of the section box or the crop to where the pointer is: that of a
    /// side, or the one that turns it.
    Stretch {
        side: usize,
        at: Vec2,
        aspect: f32,
    },
    /// Lets go of it.
    Stretched,
    /// The pointer is over it, while something is drawn there.
    Hover {
        at: Vec2,
        aspect: f32,
    },
    /// Takes what is selected further, or takes hold of it.
    Pull(Pull),
    /// Lets go of that, to stay there or go back.
    Dropped(bool),
}

/// A line in space, between places in plan and by elevation.
pub type Segment = [(paramaxis_core::Point2, f64); 2];

#[derive(Debug, Clone)]
pub struct View {
    /// A number that no other view has.
    pub key: u64,
    pub scene: Arc<Scene>,
    /// The same before it was cut down to the section box.
    pub whole: Arc<Scene>,
    pub section_box: Option<SectionBox>,
    /// What it is cut off at.
    pub crop: Option<CropFrame>,
    /// How far round the walls lie, for the box to be turned to.
    pub square: f64,
    pub camera: Camera,
    pub selected: Arc<BTreeSet<ElementId>>,
    pub style: VisualStyle,
    pub detail: DetailLevel,
    /// What casts shadows, if anything does.
    pub sun: Option<Sunlight>,
    /// The sun's path, as pairs of points.
    pub sky: Arc<Vec<[f32; 3]>>,
    /// What draws its lines.
    pub pens: Arc<Pens>,
    /// It can be moved and zoomed, but not turned.
    pub locked: bool,
    /// It is looked about in from one place, not from all round.
    pub on_foot: bool,
    /// What clicks do not pick.
    pub skip: Arc<BTreeSet<ElementId>>,
    /// Whether things can be dragged, and if so without being selected first.
    pub drags: Option<bool>,
    /// What is being dragged.
    pub carried: Option<Box<Carried>>,
    /// Lines being drawn, through points in plan and by elevation, while the
    /// pointer is followed.
    pub sketch: Option<Arc<Vec<(paramaxis_core::Point2, f64)>>>,
    /// The work plane, as lines, when it is shown.
    pub plane_grid: Option<Arc<Vec<Segment>>>,
}

impl View {
    /// Shows something else, or no more of it than is in a box.
    pub fn show(&mut self, whole: Arc<Scene>, within: Option<SectionBox>) {
        let is_same = Arc::ptr_eq(&whole, &self.whole) && within == self.section_box;
        if within.is_some() && is_same {
            return;
        }
        self.scene = match &within {
            Some(within) => Arc::new(whole.cut(within)),
            None => whole.clone(),
        };
        self.whole = whole;
        self.section_box = within;
    }

    /// Applies a camera move, or returns what a pick found.
    pub fn update(&mut self, message: Message) -> Option<(Option<ElementId>, Choice)> {
        match message {
            Message::Orbit(_) if self.locked => {}
            Message::Orbit(delta) if self.on_foot => self.camera.look(delta),
            Message::Orbit(delta) => self.camera.orbit(delta),
            Message::Pan(delta, view) => self.camera.pan(delta, view),
            Message::Zoom { factor, at, aspect } if self.on_foot => {
                // Half a metre for each notch of a wheel.
                self.camera.step(-factor.ln() * 4.0, at, aspect);
            }
            Message::Zoom { factor, at, aspect } => self.camera.zoom(factor, at, aspect),
            Message::Pick { at, aspect, choice } => {
                return Some((self.under(at, aspect), choice));
            }
            Message::Stretch { side, at, aspect } if side >= cropping::FIRST => {
                if let Some(changed) = cropping::changed(self, side, at, aspect) {
                    self.crop = Some(changed);
                }
            }
            Message::Stretch { side, at, aspect } => {
                let ray = self.camera.ray(at, aspect);
                let changed = self.section_box.as_ref();
                let changed = changed.and_then(|of| section_box::changed(self, of, side, ray));
                if changed.is_some() {
                    self.show(self.whole.clone(), changed);
                }
            }
            // Those are for the app.
            Message::Hover { .. }
            | Message::Menu { .. }
            | Message::Stretched
            | Message::Pull(_)
            | Message::Dropped(_) => {}
        }
        None
    }

    /// Which handle is at a place in it.
    pub fn handle_at(&self, at: Point, size: iced::Size) -> Option<usize> {
        let crop = cropping::handle_at(self, at, size);
        crop.or_else(|| section_box::handle_at(self, at, size))
    }

    pub fn under(&self, at: Vec2, aspect: f32) -> Option<ElementId> {
        self.hit(at, aspect).map(|(_, id)| id)
    }

    /// The same, with where in the scene that is.
    pub fn hit(&self, at: Vec2, aspect: f32) -> Option<(Vec3, ElementId)> {
        if !cropping::keeps(self, at, aspect) {
            return None;
        }
        let ray = self.camera.ray(at, aspect);
        let (far, id) = self.scene.hit_but(ray, self.detail, &self.skip)?;
        Some((ray.origin + ray.direction * far, id))
    }

    pub fn view(&self) -> Element<'_, Message> {
        let model = iced::widget::shader(self).width(Fill).height(Fill);
        let bare = self.section_box.is_none() && self.crop.is_none();
        let bare = bare && self.plane_grid.is_none();
        if bare && self.carried.is_none() && self.sketch.is_none() {
            return model.into();
        }
        let overlay = iced::widget::canvas(section_box::Overlay(self));
        iced::widget::stack![model, overlay.width(Fill).height(Fill)].into()
    }
}

/// Something that may be on its way elsewhere.
#[derive(Debug)]
struct Held {
    /// Where the pointer started, and where it is.
    start: Point,
    at: Point,
    has_moved: bool,
    /// Whether it is one of several, which a click would leave by itself.
    is_one_of: bool,
    /// A distance typed on the way.
    typed: String,
}

#[derive(Debug, Default)]
pub struct State {
    drag: Option<Drag>,
    /// The handle of the section box that is held.
    side: Option<usize>,
    held: Option<Held>,
    modifiers: keyboard::Modifiers,
}

impl Held {
    fn pull(&self, modifiers: keyboard::Modifiers, bounds: Rectangle) -> Pull {
        Pull {
            from: normalised(self.start, bounds),
            at: normalised(self.at, bounds),
            size: bounds.size(),
            up: modifiers.alt(),
            straight: modifiers.shift(),
            length: crate::elevation::typed(&self.typed),
        }
    }
}

impl View {
    /// What can be dragged from a place: anything that is selected, unless a
    /// click is to add to that.
    fn held_at(&self, at: Point, bounds: Rectangle, choice: Choice) -> Option<Held> {
        let first = self.drags.filter(|_| choice == Choice::Replace)?;
        let under = self.under(normalised(at, bounds), bounds.width / bounds.height)?;
        let is_chosen = self.selected.contains(&under);
        (is_chosen || first).then(|| Held {
            start: at,
            at,
            has_moved: false,
            is_one_of: is_chosen && self.selected.len() > 1,
            typed: String::new(),
        })
    }
}

/// Pointer position as normalised device coordinates, Y up.
fn normalised(point: Point, bounds: Rectangle) -> Vec2 {
    Vec2::new(
        point.x / bounds.width * 2.0 - 1.0,
        1.0 - point.y / bounds.height * 2.0,
    )
}

impl shader::Program<Message> for &View {
    type State = State;
    type Primitive = Primitive;

    fn update(
        &self,
        state: &mut State,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<shader::Action<Message>> {
        let publish = |message| Some(shader::Action::publish(message).and_capture());
        let aspect = bounds.width / bounds.height;
        match event {
            Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                state.modifiers = *modifiers;
                let held = state.held.as_ref().filter(|h| h.has_moved)?;
                publish(Message::Pull(held.pull(*modifiers, bounds)))
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key, .. }) if state.held.is_some() => {
                use keyboard::{Key, key::Named};
                let held = state.held.as_mut().filter(|h| h.has_moved)?;
                match key {
                    Key::Named(Named::Escape) => {
                        state.held = None;
                        return publish(Message::Dropped(false));
                    }
                    Key::Named(Named::Enter) => {
                        state.held = None;
                        return publish(Message::Dropped(true));
                    }
                    Key::Named(Named::Backspace) => drop(held.typed.pop()),
                    Key::Character(c) => {
                        let wanted = |c: &char| c.is_ascii_digit() || ".m".contains(*c);
                        held.typed.extend(c.chars().filter(wanted));
                    }
                    _ => return None,
                }
                publish(Message::Pull(held.pull(state.modifiers, bounds)))
            }
            Event::Mouse(event) => match *event {
                mouse::Event::ButtonPressed(button) => {
                    let at = cursor.position_in(bounds)?;
                    if button == mouse::Button::Left
                        && let Some(side) = self.handle_at(at, bounds.size())
                    {
                        state.side = Some(side);
                        return Some(shader::Action::capture());
                    }
                    if button == mouse::Button::Left {
                        let choice = Choice::from(state.modifiers);
                        state.held = self.held_at(at, bounds, choice);
                        let at = normalised(at, bounds);
                        if state.held.as_ref().is_some_and(|h| h.is_one_of) {
                            // Whether that is a click is known once it is let go.
                            return Some(shader::Action::capture());
                        }
                        return publish(Message::Pick { at, aspect, choice });
                    }
                    state.drag = Some(Drag::new(button, cursor.position()?));
                    Some(shader::Action::capture())
                }
                mouse::Event::ButtonReleased(mouse::Button::Left) if state.side.is_some() => {
                    state.side = None;
                    publish(Message::Stretched)
                }
                mouse::Event::ButtonReleased(mouse::Button::Left) if state.held.is_some() => {
                    let held = state.held.take()?;
                    if held.has_moved {
                        return publish(Message::Dropped(true));
                    }
                    if !held.is_one_of {
                        return Some(shader::Action::capture());
                    }
                    let (at, choice) = (normalised(held.start, bounds), Choice::Replace);
                    publish(Message::Pick { at, aspect, choice })
                }
                mouse::Event::ButtonReleased(button)
                    if state.drag.as_ref().is_some_and(|d| d.button() == button) =>
                {
                    let Some(window) = state.drag.take()?.clicked() else {
                        return Some(shader::Action::capture());
                    };
                    let at = normalised(window - (bounds.position() - Point::ORIGIN), bounds);
                    publish(Message::Menu { at, aspect, window })
                }
                mouse::Event::CursorMoved { position } => {
                    if let Some(side) = state.side {
                        let at = Point::ORIGIN + (position - bounds.position());
                        let at = normalised(at, bounds);
                        return publish(Message::Stretch { side, at, aspect });
                    }
                    if let Some(held) = &mut state.held {
                        held.at = Point::ORIGIN + (position - bounds.position());
                        held.has_moved |= held.start.distance(held.at) > DRAG_THRESHOLD;
                        if !held.has_moved {
                            return None;
                        }
                        return publish(Message::Pull(held.pull(state.modifiers, bounds)));
                    }
                    if state.drag.is_none() && self.sketch.is_some() {
                        let at = Point::ORIGIN + (position - bounds.position());
                        let at = normalised(at, bounds);
                        return publish(Message::Hover { at, aspect });
                    }
                    // What the pointer is over is drawn larger.
                    if state.drag.is_none() && (self.section_box.is_some() || self.crop.is_some()) {
                        return Some(shader::Action::request_redraw());
                    }
                    let drag = state.drag.as_mut()?;
                    let moved = drag.moved(position)?;
                    let delta = Vec2::new(moved.x, moved.y);
                    // Middle pans and Shift+middle orbits. Right also orbits, for trackpads.
                    let pan = drag.button() == mouse::Button::Middle && !state.modifiers.shift();
                    publish(if pan {
                        Message::Pan(delta, Vec2::new(bounds.width, bounds.height))
                    } else {
                        Message::Orbit(delta)
                    })
                }
                mouse::Event::WheelScrolled { delta } => {
                    let at = normalised(cursor.position_in(bounds)?, bounds);
                    let steps = match delta {
                        mouse::ScrollDelta::Lines { y, .. } => y,
                        mouse::ScrollDelta::Pixels { y, .. } => y / 50.0,
                    };
                    let factor = 0.88f32.powf(steps);
                    publish(Message::Zoom { factor, at, aspect })
                }
                _ => None,
            },
            _ => None,
        }
    }

    fn draw(&self, _state: &State, _cursor: mouse::Cursor, _bounds: Rectangle) -> Primitive {
        Primitive {
            key: self.key,
            scene: self.scene.clone(),
            projection: Projection::Perspective(self.camera),
            selected: self.selected.clone(),
            style: self.style,
            sight: self.detail.into(),
            sun: self.sun,
            sky: self.sky.clone(),
            pens: self.pens.clone(),
            dark: crate::plan::is_dark(),
            only_shadows: None,
        }
    }

    fn mouse_interaction(
        &self,
        state: &State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        let over = || self.handle_at(cursor.position_in(bounds)?, bounds.size());
        let is_held = state.held.as_ref().is_some_and(|h| h.has_moved);
        if state.drag.is_some() || state.side.is_some() || is_held {
            mouse::Interaction::Grabbing
        } else if over().is_some() {
            mouse::Interaction::Grab
        } else {
            mouse::Interaction::default()
        }
    }
}

#[derive(Debug)]
pub struct Primitive {
    pub key: u64,
    pub scene: Arc<Scene>,
    pub projection: Projection,
    pub selected: Arc<BTreeSet<ElementId>>,
    pub style: VisualStyle,
    pub sight: Sight,
    pub sun: Option<Sunlight>,
    pub sky: Arc<Vec<[f32; 3]>>,
    pub pens: Arc<Pens>,
    pub dark: bool,
    /// Nothing but shadows, inside an outline seen from above.
    pub only_shadows: Option<Arc<[Vec2]>>,
}

pub struct Pipeline(Renderer);

impl shader::Pipeline for Pipeline {
    fn new(device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        Self(Renderer::new(device, format))
    }

    fn trim(&mut self) {
        self.0.trim();
    }
}

impl shader::Primitive for Primitive {
    type Pipeline = Pipeline;

    fn prepare(
        &self,
        pipeline: &mut Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        viewport: &Viewport,
    ) {
        let scale = viewport.scale_factor();
        let frame = Frame {
            scene: self.scene.clone(),
            key: self.key,
            projection: self.projection,
            selected: self.selected.clone(),
            style: self.style,
            sight: self.sight,
            sun: self.sun,
            sky: self.sky.clone(),
            lines: Lines::on_screen(self.pens.clone(), scale),
            dark: self.dark,
            on_paper: false,
            only_shadows: self.only_shadows.clone(),
            size: (
                (bounds.width * scale).round() as u32,
                (bounds.height * scale).round() as u32,
            ),
        };
        pipeline.0.prepare(device, queue, &frame);
    }

    fn draw(&self, pipeline: &Pipeline, pass: &mut wgpu::RenderPass<'_>) -> bool {
        pipeline.0.draw(self.key, pass);
        true
    }
}
