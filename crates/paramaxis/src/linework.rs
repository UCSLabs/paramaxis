//! Edges that one view draws in a way of its own, and the tool that says so.

use std::collections::BTreeMap;

use iced::widget::canvas::{Frame, Path, Stroke};
use iced::{Point, Task};
use paramaxis_core::{
    BuildingModel, Category, Document, EdgeLine, EdgeView, ElementId, Line2, Pens, Place, Point2,
    Relined, Side, divide, whole_edge,
};
use paramaxis_tools::Pointer;

use crate::app::{App, Message, model_in};
use crate::plan::{ACCENT, Ink, Transform, add_line, dashed, stroke};
use crate::tool::Tool;

/// The edge that a click would change, with what it is part of.
pub type Found = (ElementId, Vec<[Place; 2]>);

#[derive(Debug)]
pub struct LineworkTool {
    /// What a click has an edge drawn as.
    pub line: EdgeLine,
    pub edge: Option<(EdgeView, Found)>,
}

impl LineworkTool {
    pub const PROMPT: &str =
        "Click an edge to draw it in the line style above, in this view only. Esc to finish.";

    /// Shows what a click would change, and what is left out of the view.
    pub fn draw(
        &self,
        frame: &mut Frame,
        view: EdgeView,
        linework: &Linework,
        place: impl Fn(Place) -> Point,
    ) {
        let left_out = linework.edges.values().flatten();
        for edge in left_out.filter(|e| e.graphics.is_none()) {
            let [a, b] = edge.ends.map(&place);
            frame.stroke(&Path::line(a, b), dashed(ACCENT));
        }
        if let Some((_, (_, lines))) = self.edge.as_ref().filter(|(on, _)| *on == view) {
            for line in lines {
                let [a, b] = line.map(&place);
                frame.stroke(&Path::line(a, b), stroke(ACCENT, 3.0));
            }
        }
    }
}

/// What one view draws in a way of its own.
#[derive(Debug, Default)]
pub struct Linework {
    pub edges: BTreeMap<ElementId, Vec<Relined>>,
    pens: Pens,
}

fn flat(p: Point2) -> Place {
    [p.x, p.y, 0.0]
}

impl Linework {
    pub fn new(doc: &Document, model: &BuildingModel, view: EdgeView, scale: u32) -> Self {
        let edges = doc.view_edges(view, model);
        let pens = match edges.is_empty() {
            true => Pens::default(),
            false => doc.pens(scale),
        };
        Self { edges, pens }
    }

    pub fn is_on(&self, id: ElementId) -> bool {
        self.edges.contains_key(&id)
    }

    /// Whether all of a line is drawn in some way already.
    pub fn is_drawn(&self, id: ElementId, ends: &[Place; 2], as_is: EdgeLine) -> bool {
        let edges = self.edges.get(&id).map_or(&[][..], Vec::as_slice);
        let parts = divide(edges, ends).into_iter();
        let mut now = parts.map(|(e, _)| e.map_or(EdgeLine::Usual, |e| e.line));
        now.all(|now| now == as_is)
    }

    /// The parts of a line that are drawn, each with how if not as usual.
    pub fn runs_of(&self, id: ElementId, points: &[Place]) -> Vec<(Option<Ink>, Vec<Place>)> {
        let edges = self.edges.get(&id).map_or(&[][..], Vec::as_slice);
        let runs = divide(edges, points).into_iter();
        let runs = runs.filter_map(|(edge, run)| {
            let own = match edge {
                None => None,
                Some(edge) => {
                    let kind = Category::Lines.kind();
                    Some(Ink::new(edge.graphics?, &self.pens, kind))
                }
            };
            Some((own, run))
        });
        runs.collect()
    }

    /// The same on a plan.
    pub fn runs(&self, id: ElementId, points: &[Point2]) -> Vec<(Option<Ink>, Vec<Point2>)> {
        if !self.is_on(id) {
            return vec![(None, points.to_vec())];
        }
        let points: Vec<_> = points.iter().copied().map(flat).collect();
        let runs = self.runs_of(id, &points).into_iter();
        let back = |run: Vec<Place>| run.iter().map(|[x, y, _]| Point2::new(*x, *y)).collect();
        runs.map(|(own, run)| (own, back(run))).collect()
    }

    /// Draws a line on a plan, with each part of it in its own way.
    pub fn draw(
        &self,
        frame: &mut Frame,
        id: ElementId,
        points: &[Point2],
        view: Transform,
        usual: Stroke<'static>,
    ) {
        let size = frame.size();
        for (own, run) in self.runs(id, points) {
            let path = Path::new(|path| add_line(path, &run, view, size));
            frame.stroke(&path, own.map_or(usual, |own| own.stroke(1.0)));
        }
    }

    /// The nearest of some lines that is not drawn as `line` already, and all
    /// of the edge that it is part of. The first counts where they coincide.
    /// `hidden` says whether there is something over it by the pointer.
    pub fn nearest(
        &self,
        all: &[(ElementId, Vec<Line2>)],
        pointer: Pointer,
        line: EdgeLine,
        hidden: impl Fn(usize, Line2) -> bool,
    ) -> Option<Found> {
        let ends = |l: &Line2| [flat(l.start), flat(l.end)];
        let mut near = vec![];
        for (i, (_, lines)) in all.iter().enumerate() {
            near.extend(lines.iter().enumerate().filter_map(|(k, l)| {
                let gap = Line2::new(l.nearest(pointer.at), pointer.at).length();
                (gap <= pointer.reach).then_some((gap, i, k))
            }));
        }
        // What is within a millimetre looks like one line.
        near.sort_by(|a, b| a.0.round().total_cmp(&b.0.round()).then(a.1.cmp(&b.1)));
        let (_, i, k) = near.into_iter().find(|(_, i, k)| {
            let (id, lines) = &all[*i];
            !self.is_drawn(*id, &ends(&lines[*k]), line) && !hidden(*i, lines[*k])
        })?;
        let (id, lines) = &all[i];
        let lines: Vec<_> = lines.iter().map(ends).collect();
        Some((*id, whole_edge(&lines, k)))
    }
}

/// An outline that ends where it begins.
pub fn closed(outline: &[Point2]) -> Vec<Point2> {
    outline.iter().chain(outline.first()).copied().collect()
}

/// The straight lines between some points.
pub fn sides(points: &[Point2]) -> Vec<Line2> {
    let pairs = points.windows(2).map(|w| Line2::new(w[0], w[1]));
    pairs.filter(|l| l.length() > 1e-6).collect()
}

/// Places just to each side of a line, as near to another as it comes.
pub fn beside(line: Line2, near: Point2) -> [Point2; 2] {
    // Clear of its ends, where other lines begin.
    let along = line.distance_along(line.nearest(near));
    let inset = (line.length() / 2.0).min(5.0);
    let middle = line.at(along.clamp(inset, line.length() - inset));
    let (x, y) = line.direction_at(0.0);
    [2.0, -2.0].map(|off| Point2::new(middle.x - y * off, middle.y + x * off))
}

impl App {
    pub fn start_linework(&mut self) {
        let line = match self.linework {
            EdgeLine::Style(id) if self.doc.line_style(id).is_err() => EdgeLine::Invisible,
            line => line,
        };
        self.tool = Some(Tool::Linework(LineworkTool { line, edge: None }));
    }

    pub fn set_linework(&mut self, line: EdgeLine) {
        if let Some(Tool::Linework(tool)) = &mut self.tool {
            tool.line = line;
            tool.edge = None;
        }
    }

    /// Draws an edge that was clicked in the tool's line style.
    pub fn restyle_edge(&mut self, view: EdgeView, found: Option<Found>) -> Task<Message> {
        let Some(Tool::Linework(tool)) = &mut self.tool else {
            return Task::none();
        };
        tool.edge = None;
        let line = tool.line;
        let Some((id, edges)) = found else {
            let why = "There is no edge there, or it is drawn like that already.";
            self.notice = Some(why.into());
            return Task::none();
        };
        let model = match view {
            EdgeView::Plan(id) => model_in(&self.doc, &self.model, &self.moments, id),
            EdgeView::Upright(side) => {
                let moment = self.doc.moment_on(&self.doc.upright(side));
                let model = moment.and_then(|m| self.moments.get(&m));
                model.unwrap_or(&self.model)
            }
        };
        let done = self.doc.transact("Linework", |t| {
            t.set_view_edges(view, model, id, &edges, line)
        });
        match done {
            Ok(()) => {
                self.notice = None;
                self.model_changed();
            }
            Err(error) => self.notice = Some(format!("Not changed: {error}")),
        }
        Task::none()
    }

    /// The edge under the pointer in a 3D view.
    pub fn edge_in_3d(&self, side: Option<Side>, at: glam::Vec2, aspect: f32) -> Option<Found> {
        let Some(Tool::Linework(tool)) = &self.tool else {
            return None;
        };
        let edges = self
            .doc
            .view_edges(EdgeView::Upright(side), self.model_on(side));
        let view = &self.view;
        let see_through = view.style == paramaxis_core::VisualStyle::Wireframe;
        let ray = view.camera.ray(at, aspect);
        let shown = (&*view.scene, see_through);
        (view.whole).edge_at(ray, view.detail, shown, &edges, tool.line)
    }
}
