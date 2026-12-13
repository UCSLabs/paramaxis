//! A family seen from above, where its parts are drawn and their corners moved.
//! Corners that land on a formula take it, so that they follow it afterwards.

use iced::widget::canvas::{self, Event, Frame, Geometry, LineDash, Path, Stroke, Text};
use iced::{Color, Element, Fill, Point, Rectangle, Renderer, Theme, mouse};
use paramaxis_core::{DataType, Document, ElementId, Point2, Prism};

use crate::menu::Drag;
use crate::plan::{ACCENT, FAINT, INK, REACH, SHEET, Transform, stroke, tone};

/// A place across or up, as a formula and what it comes to.
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    pub formula: String,
    pub at: f64,
}

/// A corner, as the formulas for its x and y.
#[derive(Debug, Clone, PartialEq)]
pub struct Spot {
    pub x: Mark,
    pub y: Mark,
}

impl Spot {
    pub fn point(&self) -> Point2 {
        Point2::new(self.x.at, self.y.at)
    }

    pub fn formulas(&self) -> [String; 2] {
        [self.x.formula.clone(), self.y.formula.clone()]
    }

    fn is_at(&self, other: &Self) -> bool {
        (self.x.at - other.x.at).hypot(self.y.at - other.y.at) < 0.01
    }
}

/// A corner of a part that can be dragged.
#[derive(Debug, Clone, PartialEq)]
pub struct Handle {
    pub solid: usize,
    /// Which of the part's formulas are its x and its y.
    pub formulas: (usize, usize),
    pub at: Point2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Draws {
    Box,
    Cylinder,
    Outline,
    Strip,
}

#[derive(Debug, Clone)]
pub enum Message {
    ViewChanged(Transform),
    Pointer(Spot),
    Clicked(Spot),
    /// A handle was let go of somewhere else.
    Dragged(Handle, Spot),
}

/// What there is to draw over and snap to.
#[derive(Debug, Default)]
pub struct Plan {
    pub prisms: Vec<Prism>,
    xs: Vec<Mark>,
    ys: Vec<Mark>,
    handles: Vec<Handle>,
    pub view: Option<Transform>,
    /// What is being drawn, and the corners of it so far.
    pub draws: Option<Draws>,
    pub corners: Vec<Spot>,
    pub pointer: Option<Spot>,
}

impl Plan {
    pub fn refresh(&mut self, doc: &Document, family: ElementId, type_id: Option<ElementId>) {
        let Some(kind) = type_id else {
            *self = Self::default();
            return;
        };
        self.prisms = doc.prisms(kind, None, 200.0).unwrap_or_default();
        // Lines at the middle, and at lengths that the family has a name for.
        let names = doc.family_parameters(family).into_iter();
        let names = names.filter(|id| doc.parameter_type(*id) == Ok(DataType::Length));
        let mut names: Vec<String> = names
            .filter_map(|id| doc.name(id).ok().map(String::from))
            .collect();
        if doc.category(family).is_ok_and(|c| c.is_hosted()) {
            names.extend(["Width".into(), "Wall Thickness".into()]);
        }
        let mut wanted = vec!["0".to_string()];
        for name in names {
            wanted.extend([
                format!("{name}/2"),
                format!("-{name}/2"),
                name.clone(),
                format!("-{name}"),
            ]);
        }
        let marks = |formulas: Vec<String>| -> Vec<Mark> {
            let values = doc.family_lengths(kind, &formulas);
            let found = formulas.into_iter().zip(values);
            let found = found.filter_map(|(formula, at)| Some(Mark { formula, at: at? }));
            let mut marks: Vec<Mark> = vec![];
            // The first to say where a place is has it.
            for mark in found {
                if marks.iter().all(|m| (m.at - mark.at).abs() > 0.01) {
                    marks.push(mark);
                }
            }
            marks
        };
        let (mut xs, mut ys) = (wanted.clone(), wanted);
        self.handles.clear();
        for (solid, part) in doc.solids(family).unwrap_or_default().iter().enumerate() {
            let formulas: Vec<String> = part.shape.formulas().into_iter().cloned().collect();
            let values = doc.family_lengths(kind, &formulas);
            for (x, y) in part.shape.points() {
                if let (Some(a), Some(b)) = (values[x], values[y]) {
                    xs.push(formulas[x].clone());
                    ys.push(formulas[y].clone());
                    self.handles.push(Handle {
                        solid,
                        formulas: (x, y),
                        at: Point2::new(a, b),
                    });
                }
            }
        }
        (self.xs, self.ys) = (marks(xs), marks(ys));
    }

    /// Starts drawing something, or stops.
    pub fn start(&mut self, draws: Option<Draws>) {
        self.draws = draws;
        self.corners.clear();
    }

    /// Takes a click. Returns whether what is being drawn is now complete.
    pub fn click(&mut self, spot: Spot) -> bool {
        let Some(draws) = self.draws else {
            return false;
        };
        let again = self.corners.last().is_some_and(|c| c.is_at(&spot));
        let closes = self.corners.len() > 2 && self.corners[0].is_at(&spot);
        match draws {
            Draws::Box | Draws::Cylinder => {
                if !again {
                    self.corners.push(spot);
                }
                self.corners.len() == 2
            }
            Draws::Outline if closes || again => self.can_finish(),
            Draws::Strip if again => self.can_finish(),
            Draws::Strip if closes => {
                self.corners.push(spot);
                true
            }
            Draws::Outline | Draws::Strip => {
                self.corners.push(spot);
                false
            }
        }
    }

    pub fn can_finish(&self) -> bool {
        match self.draws {
            Some(Draws::Outline) => self.corners.len() > 2,
            Some(Draws::Strip) => self.corners.len() > 1,
            _ => false,
        }
    }

    pub fn prompt(&self) -> &'static str {
        match (self.draws, self.corners.len()) {
            (None, _) => {
                "Drag a corner to move it. Scroll to zoom, and drag with the right button."
            }
            (Some(Draws::Box), 0) => "Click one corner.",
            (Some(Draws::Box), _) => "Click the opposite corner.",
            (Some(Draws::Cylinder), 0) => "Click the centre.",
            (Some(Draws::Cylinder), _) => "Click a place on the edge.",
            (Some(Draws::Outline), 0) => "Click the first corner.",
            (Some(Draws::Outline), _) => "Click the next corner, or the first one to close it.",
            (Some(Draws::Strip), 0) => "Click where the strip starts.",
            (Some(Draws::Strip), _) => "Click the next corner, or the last one again to finish.",
        }
    }

    /// The nearest formula on each axis, or else a round number.
    fn snap(&self, at: Point2, scale: f64) -> Spot {
        let reach = f64::from(REACH) * scale;
        // As fine as can be told apart on the screen.
        let steps = [1.0, 5.0, 10.0, 50.0, 100.0, 500.0];
        let step = steps.into_iter().find(|s| *s >= scale * 4.0);
        let step = step.unwrap_or(1000.0);
        let near = |marks: &[Mark], v: f64| {
            let near = marks.iter().filter(|m| (m.at - v).abs() <= reach);
            let near = near.min_by(|a, b| (a.at - v).abs().total_cmp(&(b.at - v).abs()));
            near.cloned().unwrap_or_else(|| {
                let at = (v / step).round() * step + 0.0;
                Mark {
                    formula: format!("{at}"),
                    at,
                }
            })
        };
        Spot {
            x: near(&self.xs, at.x),
            y: near(&self.ys, at.y),
        }
    }

    fn transform(&self, size: iced::Size) -> Transform {
        self.view.unwrap_or_else(|| {
            let points = self.prisms.iter().flat_map(|p| p.outline.iter()).copied();
            let mut points: Vec<_> = points.collect();
            if points.is_empty() {
                points = vec![Point2::new(-500.0, -500.0), Point2::new(500.0, 500.0)];
            }
            Transform::fit(&points, size).widened(1.5)
        })
    }

    pub fn view(&self) -> Element<'_, Message> {
        canvas::Canvas::new(self).width(Fill).height(Fill).into()
    }

    /// What is being drawn, as far as the pointer.
    fn sketch(&self) -> Vec<Point2> {
        let mut points: Vec<_> = self.corners.iter().map(Spot::point).collect();
        points.extend(self.pointer.iter().map(Spot::point));
        match (self.draws, &points[..]) {
            (Some(Draws::Box), [a, b]) => {
                vec![*a, Point2::new(b.x, a.y), *b, Point2::new(a.x, b.y), *a]
            }
            (Some(Draws::Cylinder), [a, b]) => {
                let mut round = crate::drawing::circle(*a, (a.x - b.x).hypot(a.y - b.y));
                round.push(round[0]);
                round
            }
            _ => points,
        }
    }
}

#[derive(Default)]
pub struct State {
    pan: Option<Drag>,
    /// A handle being dragged, and where to.
    held: Option<(Handle, Spot)>,
}

impl canvas::Program<Message> for &Plan {
    type State = State;

    fn update(
        &self,
        state: &mut State,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        let size = bounds.size();
        let view = self.transform(size);
        let publish = |message| Some(canvas::Action::publish(message));
        let inside = cursor.position_in(bounds);
        let spot = |at: Point| self.snap(view.to_model(at, size), view.scale());
        match *event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let at = inside?;
                if self.draws.is_some() {
                    return publish(Message::Clicked(spot(at))).map(canvas::Action::and_capture);
                }
                let gap = |h: &&Handle| view.to_screen(h.at, size).distance(at);
                let near = self.handles.iter().filter(|h| gap(h) <= REACH);
                let handle = near.min_by(|a, b| gap(a).total_cmp(&gap(b)))?;
                state.held = Some((handle.clone(), spot(at)));
                Some(canvas::Action::capture())
            }
            Event::Mouse(mouse::Event::ButtonPressed(button)) => {
                inside?;
                state.pan = Some(Drag::new(button, cursor.position()?));
                Some(canvas::Action::capture())
            }
            Event::Mouse(mouse::Event::ButtonReleased(button)) => {
                if state.pan.as_ref().is_some_and(|d| d.button() == button) {
                    state.pan = None;
                    return Some(canvas::Action::capture());
                }
                let (handle, to) = state.held.take()?;
                let moved = (handle.at.x - to.x.at).hypot(handle.at.y - to.y.at) > 0.01;
                match moved {
                    true => publish(Message::Dragged(handle, to)).map(canvas::Action::and_capture),
                    false => Some(canvas::Action::request_redraw()),
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                if let Some(drag) = &mut state.pan {
                    let moved = drag.moved(position)?;
                    return publish(Message::ViewChanged(view.panned(moved)));
                }
                if let Some((_, to)) = &mut state.held {
                    *to = spot(cursor.position_from(bounds.position())?);
                    return Some(canvas::Action::request_redraw().and_capture());
                }
                publish(Message::Pointer(spot(inside?)))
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
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let size = bounds.size();
        let view = self.transform(size);
        let screen = |p: Point2| view.to_screen(p, size);
        let mut frame = Frame::new(renderer, size);
        frame.fill_rectangle(Point::ORIGIN, size, tone(SHEET));
        let follow = |points: &[Point2], closed: bool| {
            Path::new(|path| {
                for (i, p) in points.iter().enumerate() {
                    match i {
                        0 => path.move_to(screen(*p)),
                        _ => path.line_to(screen(*p)),
                    }
                }
                if closed {
                    path.close();
                }
            })
        };
        let mut prisms: Vec<_> = self.prisms.iter().collect();
        prisms.sort_by(|a, b| a.high.total_cmp(&b.high));
        for prism in prisms {
            let c = prism.color;
            let fill = Color::from_rgb8(c.r, c.g, c.b).scale_alpha(0.35);
            let outline = follow(&prism.outline, true);
            frame.fill(&outline, fill);
            frame.stroke(&outline, stroke(INK, 1.0));
            if let Some(top) = &prism.top {
                frame.stroke(&follow(top, true), stroke(FAINT, 1.0));
            }
        }
        let guide = |color| Stroke {
            line_dash: LineDash {
                segments: &[6.0, 4.0],
                offset: 0,
            },
            ..stroke(color, 0.7)
        };
        // The middle, always.
        let o = screen(Point2::new(0.0, 0.0));
        let across = |y: f32| Path::line(Point::new(0.0, y), Point::new(size.width, y));
        let up = |x: f32| Path::line(Point::new(x, 0.0), Point::new(x, size.height));
        frame.stroke(&across(o.y), guide(FAINT));
        frame.stroke(&up(o.x), guide(FAINT));

        if self.draws.is_none() {
            for handle in &self.handles {
                let held = state.held.as_ref().is_some_and(|(h, _)| h == handle);
                let color = if held { ACCENT } else { INK };
                let dot = Path::circle(screen(handle.at), 3.5);
                frame.fill(&dot, tone(SHEET));
                frame.stroke(&dot, stroke(color, 1.2));
            }
        }
        let held = state.held.as_ref().map(|(_, to)| to);
        let here = held.or(self.pointer.as_ref().filter(|_| self.draws.is_some()));
        if self.draws.is_some() {
            frame.stroke(&follow(&self.sketch(), false), stroke(ACCENT, 1.8));
        }
        if let Some(spot) = here {
            let at = screen(spot.point());
            frame.stroke(&across(at.y), guide(ACCENT));
            frame.stroke(&up(at.x), guide(ACCENT));
            frame.fill(&Path::circle(at, 4.0), tone(ACCENT));
            // What it would be tied to.
            frame.fill_text(Text {
                content: format!("{}, {}", spot.x.formula, spot.y.formula),
                position: Point::new(at.x + 10.0, at.y - 18.0),
                color: tone(ACCENT),
                size: 12.0.into(),
                ..Text::default()
            });
        }
        vec![frame.into_geometry()]
    }
}

/// How far it is from the centre of a circle to a place on its edge. If that is
/// straight across from a centre at zero, the formula goes with it.
pub fn radius(centre: &Spot, edge: &Spot) -> String {
    let (x, y) = (edge.x.at - centre.x.at, edge.y.at - centre.y.at);
    if y.abs() < 0.01 && centre.x.at.abs() < 0.01 && x > 0.0 {
        return edge.x.formula.clone();
    }
    if x.abs() < 0.01 && centre.y.at.abs() < 0.01 && y > 0.0 {
        return edge.y.formula.clone();
    }
    format!("{}", (x.hypot(y) * 10.0).round() / 10.0)
}

/// Whether a family has a length that is called this.
pub fn has_length(doc: &Document, family: ElementId, name: &str) -> bool {
    let own = doc.family_parameters(family).into_iter();
    let mut own = own.filter(|id| doc.parameter_type(*id) == Ok(DataType::Length));
    own.any(|id| doc.name(id) == Ok(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan() -> Plan {
        let mark = |formula: &str, at| Mark {
            formula: formula.into(),
            at,
        };
        Plan {
            xs: vec![mark("0", 0.0), mark("Width/2", 303.0)],
            ys: vec![mark("0", 0.0)],
            ..Plan::default()
        }
    }

    fn spot(x: f64, y: f64) -> Spot {
        plan().snap(Point2::new(x, y), 1.0)
    }

    #[test]
    fn corners_take_the_formula_they_land_on() {
        assert_eq!(spot(298.0, 4.0).formulas(), ["Width/2", "0"]);
        assert_eq!(spot(251.0, -48.0).formulas(), ["250", "-50"]);
    }

    #[test]
    fn circles_follow_formulas_straight_across() {
        assert_eq!(radius(&spot(0.0, 0.0), &spot(300.0, 0.0)), "Width/2");
        assert_eq!(radius(&spot(0.0, 0.0), &spot(30.0, 40.0)), "50");
        assert_eq!(radius(&spot(100.0, 0.0), &spot(303.0, 0.0)), "203");
    }

    #[test]
    fn outlines_close_and_strips_end() {
        let mut p = plan();
        p.start(Some(Draws::Outline));
        for (x, y) in [(0.0, 0.0), (100.0, 0.0), (100.0, 100.0)] {
            assert!(!p.click(spot(x, y)));
        }
        assert!(p.click(spot(0.0, 0.0)) && p.corners.len() == 3);
        p.start(Some(Draws::Strip));
        assert!(!p.click(spot(0.0, 0.0)));
        assert!(!p.click(spot(0.0, 0.0)), "one point is no strip");
        assert!(!p.click(spot(100.0, 0.0)));
        assert!(p.click(spot(100.0, 0.0)) && p.corners.len() == 2);
    }
}
