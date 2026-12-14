//! The outlines on a view of those that enlarge parts of it: choosing one,
//! dragging it about, and opening its view.

use iced::widget::canvas::{Frame, Path};
use iced::{Point, Size};
use paramaxis_core::{
    Category, Document, Draft, ElementId, Line2, Loop, Placed, Point2, Side, stretched,
};
use paramaxis_tools::Pointer;

use crate::app::App;
use crate::cropping;
use crate::dock::Panel;
use crate::drawing::{self, Align, Drawing};
use crate::elevation::{Elevation, Source};
use crate::plan::{self, ACCENT, INK, Plan, SHEET, Transform};

/// What is held when all of one is dragged, after its four edges.
pub const WHOLE: usize = 4;

/// Part of a view that another shows larger.
#[derive(Debug, Clone, PartialEq)]
pub struct Callout {
    pub id: ElementId,
    pub name: String,
    pub part: [Point2; 2],
    /// The outline inside that, if it is not simply a rectangle.
    pub shape: Option<Loop>,
}

/// The corners of a part, in order round it.
fn corners([a, b]: [Point2; 2]) -> [Point2; 4] {
    [a, Point2::new(b.x, a.y), b, Point2::new(a.x, b.y)]
}

impl Callout {
    /// The outline of one, whose name says where its view is on the sheets.
    pub fn new(doc: &Document, view: Placed, id: ElementId, part: [Point2; 2]) -> Self {
        let shape = match view {
            Placed::Plan(id) => doc.stored_crop_shape(id).cloned(),
            Placed::Section(id) => doc.upright(Some(Side::Section(id))).crop_shape,
            _ => None,
        };
        let name = doc.name(id).unwrap_or_default();
        let name = match doc.place_on_sheet(view) {
            Some(place) => format!("{name}, {place}"),
            None => name.into(),
        };
        Self {
            id,
            name,
            part,
            shape,
        }
    }

    /// Every corner of its outline, in order.
    fn outline(&self) -> Loop {
        let plain = || corners(self.part).to_vec();
        self.shape.clone().unwrap_or_else(plain)
    }

    /// Has it show another part, with any shape that it has made to fit.
    pub fn stretch(&mut self, part: [Point2; 2]) {
        self.part = part;
        self.shape = self.shape.take().map(|s| stretched(&s, part));
    }

    /// Its edges on the screen: left, top, right and bottom.
    pub fn on_screen(&self, view: Transform, size: Size) -> [f32; 4] {
        let [a, b] = self.part.map(|q| view.to_screen(q, size));
        [a.x, b.y, b.x, a.y]
    }

    pub fn draw(&self, frame: &mut Frame, view: Transform, scale: u32) {
        let [left, top, right, bottom] = self.on_screen(view, frame.size());
        let (at, across) = (Point::new(left, top), Size::new(right - left, bottom - top));
        let path = match &self.shape {
            Some(shape) => plan::outline(shape, view, frame.size()),
            None => Path::rectangle(at, across),
        };
        frame.stroke(&path, plan::dashed(INK));
        let height = (plan::PAPER_TEXT * f64::from(scale) / view.scale()) as f32;
        let at = Point::new(left, top - height);
        plan::write(frame, &self.name, at, 0.0, height, INK, false);
    }

    /// Draws it on paper, where `paper` says that places go.
    pub fn add_to(&self, drawing: &mut Drawing, paper: impl Fn(Point2) -> Point2) {
        let corners = corners(self.part).map(&paper);
        drawing.layer = "Callouts";
        let mut outline: Vec<_> = self.outline().into_iter().map(&paper).collect();
        outline.push(outline[0]);
        drawing.dashed(outline, drawing::MEDIUM, INK);
        let at = Point2::new(corners[3].x, corners[3].y + drawing::TEXT);
        drawing.text(at, drawing::TEXT, &self.name, INK, Align::Left);
    }

    /// How far a place is from its outline.
    fn gap(&self, at: Point2) -> f64 {
        let c = self.outline();
        let sides = (0..c.len()).map(|i| Line2::new(c[i], c[(i + 1) % c.len()]));
        let gaps = sides.map(|side| Line2::new(side.nearest(at), at).length());
        gaps.fold(f64::INFINITY, f64::min)
    }

    /// The part once an edge, or all of it, has been dragged.
    pub fn dragged(&self, edge: usize, from: Point2, to: Point2) -> [Point2; 2] {
        match edge {
            WHOLE => {
                let by = (to.x - from.x, to.y - from.y);
                self.part.map(|q| Point2::new(q.x + by.0, q.y + by.1))
            }
            edge => crate::cropping::moved(self.part, edge, to),
        }
    }
}

/// The one whose outline is nearest to the pointer, if any is under it.
fn nearest(all: &[Callout], pointer: Pointer) -> Option<&Callout> {
    let near = all.iter().map(|c| (c.gap(pointer.at), c));
    let near = near.filter(|(gap, _)| *gap <= pointer.reach / 2.0);
    near.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, c)| c)
}

/// The callouts to show on an elevation or section, or on a callout of one, but
/// for that one itself.
pub fn on_side(doc: &Document, side: Side) -> Vec<Callout> {
    let all = doc.side_callouts(side).into_iter();
    let all = all.filter(|(id, _)| side != Side::Section(*id));
    all.map(|(id, part)| Callout::new(doc, Placed::Section(id), id, part))
        .collect()
}

/// Draws the one that was chosen, with its handles.
pub fn draw_chosen(frame: &mut Frame, edges: [f32; 4], near: Option<usize>) {
    let [left, top, right, bottom] = edges;
    let (at, across) = (Point::new(left, top), Size::new(right - left, bottom - top));
    frame.stroke(&Path::rectangle(at, across), plan::stroke(ACCENT, 1.5));
    cropping::draw_handles(frame, edges, (plan::tone(ACCENT), plan::tone(SHEET)), near);
}

impl Elevation {
    /// The callout whose outline is under the pointer.
    pub fn callout_at(&self, pointer: Pointer) -> Option<&Callout> {
        nearest(&self.callouts, pointer).filter(|_| self.keeps(pointer.at))
    }

    /// The one that has been clicked.
    pub fn chosen_callout(&self) -> Option<&Callout> {
        self.callouts.iter().find(|c| Some(c.id) == self.chosen)
    }
}

impl Plan {
    /// The callout whose outline is under the pointer.
    pub fn callout_at(&self, pointer: Pointer) -> Option<&Callout> {
        nearest(&self.callouts, pointer).filter(|_| self.is_shown(pointer.at))
    }

    /// The one that has been clicked.
    pub fn chosen_callout(&self) -> Option<&Callout> {
        self.callouts.iter().find(|c| Some(c.id) == self.chosen)
    }
}

fn how_to_hold(callout: &Callout) -> String {
    format!(
        "{}: drag its dots or its outline, or double-click to open it.",
        callout.name
    )
}

impl App {
    /// The callout that was clicked last in the view in hand, unless something
    /// else has been selected since.
    pub fn callout_in_hand(&self) -> Option<ElementId> {
        if !self.view.selected.is_empty() || self.tool.is_some() {
            return None;
        }
        let chosen = match self.active_view()? {
            Panel::Plan(plan) => self.plans.get(&plan)?.chosen_callout(),
            Panel::Elevation(source) => self.elevations.get(&source)?.chosen_callout(),
            _ => None,
        };
        Some(chosen?.id)
    }

    pub fn choose_side_callout(&mut self, source: Source, id: Option<ElementId>) {
        let Some(elevation) = self.elevations.get_mut(&source) else {
            return;
        };
        elevation.chosen = id;
        if let Some(callout) = elevation.chosen_callout() {
            self.notice = Some(how_to_hold(callout));
        }
    }

    /// Shows more or less in a callout of an elevation or section, as its
    /// outline was dragged.
    pub fn keep_side_callout(&mut self, source: Source) {
        let elevation = self.elevations.get(&source);
        let chosen = elevation.and_then(|e| e.chosen_callout()).cloned();
        let Some(Callout { id, part, .. }) = chosen else {
            return;
        };
        let now = self.doc.upright(Some(Side::Section(id))).crop;
        if now.map(|c| [c.low, c.high]) != Some(part.map(|q| [q.x, q.y])) {
            self.change("Move Callout", |t| t.set_side_callout(id, part));
        }
    }

    pub fn choose_callout(&mut self, view: ElementId, id: Option<ElementId>) {
        let Some(plan) = self.plans.get_mut(&view) else {
            return;
        };
        plan.chosen = id;
        if let Some(callout) = plan.chosen_callout() {
            self.notice = Some(how_to_hold(callout));
        }
    }

    /// What can be opened of what is in hand: the view of a callout or section.
    pub fn view_in_hand(&self) -> Option<Panel> {
        if let Some(callout) = self.callout_in_hand() {
            return self.view_of_mark(callout);
        }
        let mut selected = self.view.selected.iter();
        let (Some(id), None) = (selected.next(), selected.next()) else {
            return None;
        };
        self.view_of_mark(*id)
    }

    /// The view that something on a plan stands for.
    pub fn view_of_mark(&self, id: ElementId) -> Option<Panel> {
        if self.doc.view_kind(id).is_ok() {
            return Some(Panel::Plan(id));
        }
        if let Some(Draft::Reference { to, .. }) = self.doc.draft(id) {
            return crate::referring::panel_of((*to)?);
        }
        let is_section = self.doc.category(id) == Ok(Category::Sections);
        is_section.then_some(Panel::Elevation(Source::Section(id)))
    }

    /// Shows more or less in a callout, as its outline was dragged.
    pub fn keep_callout(&mut self, view: ElementId) {
        let plan = self.plans.get(&view);
        let Some(Callout { id, part, .. }) = plan.and_then(|p| p.chosen_callout()).cloned() else {
            return;
        };
        if self.doc.stored_crop(id) == Some(part) {
            return;
        }
        let is_off = self.doc.crop(id).is_none();
        self.change("Move Callout", |t| {
            t.stretch_crop(id, part)?;
            t.set_crop_off(id, is_off)
        });
    }
}
