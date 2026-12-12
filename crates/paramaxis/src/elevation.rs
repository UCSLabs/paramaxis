//! Elevation and section views: the model drawn flat by the GPU, with cut
//! faces, levels and grids drawn over it.

use std::collections::BTreeSet;
use std::sync::Arc;

use glam::{Vec2, Vec3};
use iced::widget::canvas::{self, Frame, Path};
use iced::widget::{shader, stack};
use iced::{Element, Event, Fill, Point, Rectangle, Renderer, Size, Theme, keyboard, mouse};
use paramaxis_core::{BuildingModel, Document, ElementId, Point2};
use paramaxis_tools::{
    CutFace, Facing, LevelTool, Plane, cut_faces, depths, extent, round_elevation,
};
use paramaxis_view::{FlatView, Projection, Scene};

use crate::menu::Drag;
use crate::plan::{
    ACCENT, CUT_FILL, Choice, FAINT, INK, REACH, SHEET, Transform, dashed, label, stroke,
};
use crate::viewport;

/// How far the pointer must move to drag a level, in pixels.
const DRAG_THRESHOLD: f32 = 4.0;

/// Which view this is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    Facing(Facing),
    Section(ElementId),
}

impl Source {
    /// A number that no other view of the model has. The 3D view is 0.
    fn key(self) -> u64 {
        match self {
            Self::Facing(facing) => 1 + facing as u64,
            Self::Section(id) => 16 + id.number(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    ViewChanged(Transform),
    Picked(Option<ElementId>, Choice),
    LevelDragged(ElementId, f64),
    /// The pointer's elevation, and how far 10 pixels is.
    Pointer(f64, f64),
    Clicked(f64, f64),
    /// A right click on something, and where in the window.
    Menu(Option<ElementId>, Point),
}

/// A level or grid as it appears here.
struct Datum {
    id: ElementId,
    name: String,
    /// Elevation of a level, or distance across of a grid.
    at: f64,
}

pub struct Elevation {
    source: Source,
    plane: Plane,
    /// How far beyond the plane the view starts, and how far it then sees.
    range: (f64, f64),
    /// Left and right limits of a section.
    crop: Option<(f64, f64)>,
    extent: Option<[(f64, f64); 2]>,
    faces: Vec<CutFace>,
    levels: Vec<Datum>,
    grids: Vec<Datum>,
    view: Option<Transform>,
}

impl Elevation {
    /// `None` if the section it is for no longer exists.
    pub fn new(doc: &Document, model: &BuildingModel, source: Source) -> Option<Self> {
        let mut elevation = Self {
            source,
            plane: Plane::facing(Facing::South),
            range: (0.0, 1.0),
            crop: None,
            extent: None,
            faces: vec![],
            levels: vec![],
            grids: vec![],
            view: None,
        };
        elevation.refresh(doc, model).then_some(elevation)
    }

    /// Follows the document. Returns false if there is nothing left to show.
    pub fn refresh(&mut self, doc: &Document, model: &BuildingModel) -> bool {
        match self.source {
            Source::Facing(facing) => {
                self.plane = Plane::facing(facing);
                let (near, far) = depths(model, &self.plane).unwrap_or((0.0, 0.0));
                self.range = (near - 1000.0, far - near + 2000.0);
                self.extent = extent(model, &self.plane);
            }
            Source::Section(id) => {
                let Ok((line, depth)) = doc.section_cut(id) else {
                    return false;
                };
                self.plane = Plane::section(line);
                self.range = (0.0, depth);
                self.crop = Some((0.0, line.length()));
                self.extent = extent(model, &self.plane).map(|[_, heights]| {
                    // What lies outside the line is not shown.
                    [(0.0, line.length()), heights]
                });
                self.faces = cut_faces(model, &self.plane);
            }
        }
        let levels = doc.levels().into_iter().map(|id| Datum {
            id,
            name: doc.name(id).unwrap_or_default().into(),
            at: doc.elevation(id).unwrap_or_default(),
        });
        self.levels = levels.collect();
        let (fx, fy) = self.plane.forward();
        let grids = doc.grids().into_iter().filter_map(|(id, line)| {
            // Only grids seen end on are a single line here.
            let (dx, dy) = (line.end.x - line.start.x, line.end.y - line.start.y);
            let along = (dx * fx + dy * fy).abs() / line.length();
            (along > 0.9999).then(|| Datum {
                id,
                name: doc.name(id).unwrap_or_default().into(),
                at: self.plane.across(line.start),
            })
        });
        self.grids = grids.collect();
        true
    }

    pub fn set_view(&mut self, view: Option<Transform>) {
        self.view = view;
    }

    fn transform(&self, size: Size) -> Transform {
        self.view.unwrap_or_else(|| {
            let [(left, right), (bottom, top)] =
                self.extent.unwrap_or([(-7500.0, 7500.0), (0.0, 0.0)]);
            let heights = self.levels.iter().map(|l| l.at);
            let (bottom, top) = heights.fold((bottom, top), |(a, b), z| (a.min(z), b.max(z)));
            // Room at the sides for the names of levels.
            let margin = (right - left) * 0.1;
            let corners = [
                Point2::new(left - margin, bottom - 500.0),
                Point2::new(right + margin, top + 500.0),
            ];
            Transform::fit(&corners, size)
        })
    }

    fn flat_view(&self, scene: &Scene, size: Size) -> FlatView {
        let transform = self.transform(size);
        let centre = transform.to_model(Point::new(size.width / 2.0, size.height / 2.0), size);
        let (fx, fy) = self.plane.forward();
        FlatView {
            centre: scene.locate(self.plane.point(centre.x, self.range.0), centre.y),
            forward: Vec3::new(fx as f32, fy as f32, 0.0),
            half_height: (transform.scale() / 2000.0) as f32 * size.height,
            depth: (self.range.1 / 1000.0) as f32,
        }
    }

    pub fn view<'a>(
        &'a self,
        scene: &'a Arc<Scene>,
        selected: &'a Arc<BTreeSet<ElementId>>,
        tool: Option<&'a LevelTool>,
        picking: bool,
    ) -> Element<'a, Message> {
        let model = shader(Model {
            elevation: self,
            scene,
            selected,
        });
        let overlay = canvas::Canvas::new(Overlay {
            elevation: self,
            scene,
            selected,
            tool,
            picking,
        });
        stack![
            model.width(Fill).height(Fill),
            overlay.width(Fill).height(Fill)
        ]
        .into()
    }
}

/// The GPU's part of the view.
struct Model<'a> {
    elevation: &'a Elevation,
    scene: &'a Arc<Scene>,
    selected: &'a Arc<BTreeSet<ElementId>>,
}

impl shader::Program<Message> for Model<'_> {
    type State = ();
    type Primitive = viewport::Primitive;

    fn draw(&self, _: &(), _: mouse::Cursor, bounds: Rectangle) -> viewport::Primitive {
        let view = self.elevation.flat_view(self.scene, bounds.size());
        viewport::Primitive {
            key: self.elevation.source.key(),
            scene: self.scene.clone(),
            projection: Projection::Flat(view),
            selected: self.selected.clone(),
        }
    }
}

/// Everything drawn over the model, and all the input.
struct Overlay<'a> {
    elevation: &'a Elevation,
    scene: &'a Arc<Scene>,
    selected: &'a Arc<BTreeSet<ElementId>>,
    tool: Option<&'a LevelTool>,
    /// Whether a click selects. Other tools have no use for this view.
    picking: bool,
}

#[derive(Default)]
struct State {
    pan: Option<Drag>,
    /// A level being dragged: where the pointer started, and whether it has moved.
    level: Option<(ElementId, Point, bool)>,
    modifiers: keyboard::Modifiers,
}

impl Overlay<'_> {
    fn level_under(&self, at: Point, size: Size) -> Option<ElementId> {
        let view = self.elevation.transform(size);
        let gap = |l: &Datum| (view.to_screen(Point2::new(0.0, l.at), size).y - at.y).abs();
        let levels = self.elevation.levels.iter().map(|l| (gap(l), l.id));
        levels
            .filter(|(gap, _)| *gap <= REACH / 2.0)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, id)| id)
    }

    fn pick(&self, at: Point, size: Size) -> Option<ElementId> {
        let view = self.elevation.transform(size);
        let across = view.to_model(at, size).x;
        let crop = self.elevation.crop;
        if crop.is_some_and(|(a, b)| across < a || across > b) {
            return None;
        }
        // Cut faces are on the plane itself, so nothing is in front of them.
        let height = view.to_model(at, size).y;
        let faces = self.elevation.faces.iter();
        let faces = faces.filter(|f| f.contains(across, height));
        faces.map(|f| f.id).next_back().or_else(|| {
            let ndc = Vec2::new(
                at.x / size.width * 2.0 - 1.0,
                1.0 - at.y / size.height * 2.0,
            );
            let flat = self.elevation.flat_view(self.scene, size);
            self.scene.pick(flat.ray(ndc, size.width / size.height))
        })
    }

    /// Where a level being dragged has got to.
    fn dragged_to(&self, at: Point, size: Size) -> f64 {
        let view = self.elevation.transform(size);
        round_elevation(view.to_model(at, size).y, f64::from(REACH) * view.scale())
    }
}

impl canvas::Program<Message> for Overlay<'_> {
    type State = State;

    fn update(
        &self,
        state: &mut State,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        let size = bounds.size();
        let publish = |message| Some(canvas::Action::publish(message));
        let inside = cursor.position_in(bounds);
        let view = self.elevation.transform(size);
        let reach = f64::from(REACH) * view.scale();
        match *event {
            Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                state.modifiers = modifiers;
                None
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let at = inside?;
                if self.tool.is_some() {
                    let z = view.to_model(at, size).y;
                    return publish(Message::Clicked(z, reach)).map(canvas::Action::and_capture);
                }
                if !self.picking {
                    return None;
                }
                let choice = Choice::from(state.modifiers);
                if let Some(level) = self.level_under(at, size) {
                    state.level = Some((level, at, false));
                    return publish(Message::Picked(Some(level), choice))
                        .map(canvas::Action::and_capture);
                }
                publish(Message::Picked(self.pick(at, size), choice))
                    .map(canvas::Action::and_capture)
            }
            Event::Mouse(mouse::Event::ButtonPressed(button)) => {
                inside?;
                state.pan = Some(Drag::new(button, cursor.position()?));
                Some(canvas::Action::capture())
            }
            Event::Mouse(mouse::Event::ButtonReleased(button)) => {
                if state.pan.as_ref().is_some_and(|d| d.button() == button) {
                    let Some(at) = state.pan.take()?.clicked() else {
                        return Some(canvas::Action::capture());
                    };
                    let local = at - (bounds.position() - Point::ORIGIN);
                    let under = self.level_under(local, size);
                    let under = under.or_else(|| self.pick(local, size));
                    return publish(Message::Menu(under, at)).map(canvas::Action::and_capture);
                }
                let (level, _, moved) = state.level.take()?;
                let at = cursor.position_from(bounds.position())?;
                moved.then(|| {
                    let to = self.dragged_to(at, size);
                    canvas::Action::publish(Message::LevelDragged(level, to))
                })
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                if let Some(drag) = &mut state.pan {
                    let moved = drag.moved(position)?;
                    return publish(Message::ViewChanged(view.panned(moved)));
                }
                if let Some((_, start, moved)) = &mut state.level {
                    let at = cursor.position_from(bounds.position())?;
                    *moved |= start.distance(at) > DRAG_THRESHOLD;
                    return Some(canvas::Action::request_redraw());
                }
                self.tool?;
                publish(Message::Pointer(view.to_model(inside?, size).y, reach))
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let view = view.scrolled(delta, inside?, size);
                publish(Message::ViewChanged(view)).map(canvas::Action::and_capture)
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        state: &State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let size = bounds.size();
        let view = self.elevation.transform(size);
        let screen = |x, z| view.to_screen(Point2::new(x, z), size);
        let mut frame = Frame::new(renderer, size);

        let outlines = |faces: &[&CutFace]| {
            Path::new(|path| {
                for f in faces {
                    let mut corners = f.outline.iter().map(|(x, z)| screen(*x, *z));
                    if let Some(first) = corners.next() {
                        path.move_to(first);
                        corners.for_each(|p| path.line_to(p));
                        path.close();
                    }
                }
            })
        };
        let (chosen, rest): (Vec<_>, Vec<_>) =
            (self.elevation.faces.iter()).partition(|f| self.selected.contains(&f.id));
        for (faces, fill) in [(rest, CUT_FILL), (chosen, ACCENT.scale_alpha(0.5))] {
            let path = outlines(&faces);
            frame.stroke(&path, stroke(INK, 3.0));
            frame.fill(&path, fill);
        }
        if let Some((left, right)) = self.elevation.crop {
            let (a, b) = (screen(left, 0.0).x, screen(right, 0.0).x);
            let full = |width: f32| Size::new(width.max(0.0), size.height);
            frame.fill_rectangle(Point::ORIGIN, full(a), SHEET);
            frame.fill_rectangle(Point::new(b, 0.0), full(size.width - b), SHEET);
        }

        for grid in &self.elevation.grids {
            let x = screen(grid.at, 0.0).x;
            let color = self.color_of(grid.id);
            frame.stroke(
                &Path::line(Point::new(x, 28.0), Point::new(x, size.height)),
                dashed(color),
            );
            frame.stroke(&Path::circle(Point::new(x, 16.0), 11.0), stroke(color, 1.0));
            label(&mut frame, grid.name.clone(), Point::new(x, 16.0), color);
        }
        for level in &self.elevation.levels {
            let moving = state
                .level
                .filter(|(id, _, moved)| *id == level.id && *moved);
            let at = moving.and_then(|_| cursor.position_from(bounds.position()));
            match at.map(|at| self.dragged_to(at, size)) {
                Some(to) => draw_level(&mut frame, &level.name, to, screen(0.0, to).y, ACCENT),
                None => {
                    let y = screen(0.0, level.at).y;
                    draw_level(
                        &mut frame,
                        &level.name,
                        level.at,
                        y,
                        self.color_of(level.id),
                    );
                }
            }
        }
        if let Some(tool) = self.tool
            && let Some(at) = tool.at()
        {
            let name = if tool.typed().is_empty() {
                "New level".into()
            } else {
                format!("{}|", tool.typed())
            };
            draw_level(&mut frame, &name, at, screen(0.0, at).y, ACCENT);
        }
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        state: &State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        let Some(at) = cursor.position_in(bounds) else {
            return mouse::Interaction::default();
        };
        if state.pan.is_some() {
            mouse::Interaction::Grabbing
        } else if self.tool.is_some() {
            mouse::Interaction::Crosshair
        } else if self.picking && self.level_under(at, bounds.size()).is_some() {
            mouse::Interaction::ResizingVertically
        } else {
            mouse::Interaction::default()
        }
    }
}

impl Overlay<'_> {
    fn color_of(&self, id: ElementId) -> iced::Color {
        if self.selected.contains(&id) {
            ACCENT
        } else {
            FAINT
        }
    }
}

fn draw_level(frame: &mut Frame, name: &str, at: f64, y: f32, color: iced::Color) {
    let width = frame.width();
    frame.stroke(
        &Path::line(Point::new(0.0, y), Point::new(width, y)),
        dashed(color),
    );
    let shown = format!("{name}   {}", crate::properties::number(at, ""));
    let half = shown.chars().count() as f32 * 3.4 + 8.0;
    label(frame, shown, Point::new(width - half, y - 10.0), color);
}
