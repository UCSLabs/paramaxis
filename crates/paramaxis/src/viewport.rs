//! Hosts the 3D view in an iced shader widget and turns pointer input into camera moves.

use std::collections::BTreeSet;
use std::sync::Arc;

use glam::Vec2;
use iced::widget::shader::{self, Viewport};
use iced::{Element, Event, Fill, Point, Rectangle, keyboard, mouse, wgpu};
use paramaxis_core::{DetailLevel, ElementId, Sight, VisualStyle};
use paramaxis_view::{Camera, Frame, Projection, Renderer, Scene, Sunlight};

use crate::menu::Drag;
use crate::plan::Choice;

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
}

#[derive(Debug, Clone)]
pub struct View {
    /// A number that no other view has.
    pub key: u64,
    pub scene: Arc<Scene>,
    pub camera: Camera,
    pub selected: Arc<BTreeSet<ElementId>>,
    pub style: VisualStyle,
    pub detail: DetailLevel,
    /// What casts shadows, if anything does.
    pub sun: Option<Sunlight>,
    /// The sun's path, as pairs of points.
    pub sky: Arc<Vec<[f32; 3]>>,
    /// It can be moved and zoomed, but not turned.
    pub locked: bool,
}

impl View {
    /// Applies a camera move, or returns what a pick found.
    pub fn update(&mut self, message: Message) -> Option<(Option<ElementId>, Choice)> {
        match message {
            Message::Orbit(_) if self.locked => {}
            Message::Orbit(delta) => self.camera.orbit(delta),
            Message::Pan(delta, view) => self.camera.pan(delta, view),
            Message::Zoom { factor, at, aspect } => self.camera.zoom(factor, at, aspect),
            Message::Pick { at, aspect, choice } => {
                return Some((self.under(at, aspect), choice));
            }
            // Opened by the app.
            Message::Menu { .. } => {}
        }
        None
    }

    pub fn under(&self, at: Vec2, aspect: f32) -> Option<ElementId> {
        let ray = self.camera.ray(at, aspect);
        self.scene.pick_at(ray, self.detail)
    }

    pub fn view(&self) -> Element<'_, Message> {
        iced::widget::shader(self).width(Fill).height(Fill).into()
    }
}

#[derive(Debug, Default)]
pub struct State {
    drag: Option<Drag>,
    modifiers: keyboard::Modifiers,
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
                None
            }
            Event::Mouse(event) => match *event {
                mouse::Event::ButtonPressed(button) => {
                    let at = cursor.position_in(bounds)?;
                    if button == mouse::Button::Left {
                        let at = normalised(at, bounds);
                        let choice = Choice::from(state.modifiers);
                        return publish(Message::Pick { at, aspect, choice });
                    }
                    state.drag = Some(Drag::new(button, cursor.position()?));
                    Some(shader::Action::capture())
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
            dark: crate::plan::is_dark(),
        }
    }

    fn mouse_interaction(
        &self,
        state: &State,
        _bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if state.drag.is_some() {
            mouse::Interaction::Grabbing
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
    pub dark: bool,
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
            dark: self.dark,
            on_paper: false,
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
