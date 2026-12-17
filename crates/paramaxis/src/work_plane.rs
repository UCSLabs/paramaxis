//! The work plane: choosing it, showing it as a grid and looking straight at
//! it.

use std::fmt;
use std::sync::Arc;

use iced::widget::canvas::{Frame, Path, Text};
use iced::widget::{column, pick_list, row, space, text};
use iced::{Center, Element, Fill, Point, alignment};
use paramaxis_core::{Category, Document, Line2, Point2, Surface, WorkPlane};

use crate::app::{App, Command};
use crate::dialog::{action, cancel, main, title};
use crate::dock::Panel;
use crate::elevation::Source;
use crate::plan::{ACCENT, Transform, stroke, tone};

const TEXT_SIZE: f32 = 12.0;

/// Nearer together than this, in pixels, lines of the grid would be a blur.
const NEAREST: f64 = 14.0;

/// The dialog, as far as it has been filled in.
#[derive(Debug, Clone, Default)]
pub struct Draft {
    /// What is drawn on now, and what it would be.
    current: Option<WorkPlane>,
    chosen: Option<WorkPlane>,
    /// How many of the things selected are model lines or text.
    lines: usize,
    problem: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    Choose(Option<WorkPlane>),
    /// Takes the plane of whatever is clicked next.
    Pick,
    /// Leaves it where it is when what it belongs to moves.
    Detach,
    MoveLines,
    Apply,
    Cancel,
}

/// The work plane as a view draws it.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub surface: Surface,
    pub name: String,
}

impl Draft {
    pub fn new(app: &App) -> Self {
        let selected = app.view.selected.iter();
        Self {
            current: app.work_plane,
            chosen: app.work_plane,
            lines: selected
                .filter(|id| app.doc.plane_under(**id).is_some())
                .count(),
            problem: None,
        }
    }
}

impl App {
    pub fn update_work_plane(&mut self, message: Message) {
        match message {
            Message::Help => {}
            Message::Choose(plane) => self.review.plane.chosen = plane,
            Message::Pick => {
                self.review.page = None;
                self.run(Command::Select);
                self.picking_plane = true;
            }
            Message::Detach => {
                let now = self.review.plane.chosen;
                let surface = now.and_then(|p| self.doc.surface(&p).ok());
                self.review.plane.chosen = surface.map(|s| match s {
                    Surface::Flat(z) => WorkPlane::Flat(z),
                    Surface::Upright(line) => WorkPlane::Upright(line),
                });
            }
            Message::MoveLines => {
                let Some(plane) = self.review.plane.chosen else {
                    return;
                };
                let selected = self.view.selected.clone();
                self.notice = None;
                self.change("Move to Work Plane", |t| {
                    let lines: Vec<_> = selected.iter().copied().collect();
                    let mut lines = lines.into_iter();
                    lines.try_for_each(|id| match t.plane_under(id) {
                        Some(_) => t.set_work_plane(id, plane),
                        None => Ok(()),
                    })
                });
                match &self.notice {
                    None => self.update_work_plane(Message::Apply),
                    problem => self.review.plane.problem = problem.clone(),
                }
            }
            Message::Apply => {
                self.review.page = None;
                self.set_work_plane(self.review.plane.chosen);
            }
            Message::Cancel => self.review.page = None,
        }
    }

    pub fn set_work_plane(&mut self, plane: Option<WorkPlane>) {
        self.work_plane = plane;
        self.picking_plane = false;
        if let Some(crate::tool::Tool::ModelLine(tool)) = &mut self.tool {
            tool.plane = plane;
        }
        if let Some(crate::tool::Tool::Text(tool)) = &mut self.tool {
            tool.plane = plane;
        }
        self.sync_views();
    }

    /// Draws on the plane of something that was clicked.
    pub fn take_plane_of(&mut self, id: paramaxis_core::ElementId) {
        match self.doc.plane_of(id) {
            Ok(plane) => {
                self.set_work_plane(Some(plane));
                let name = self.doc.plane_name(&plane);
                self.notice = Some(format!("The work plane is now: {name}."));
            }
            Err(problem) => {
                self.notice = Some(format!("{problem}. Click something else, or press Esc."));
            }
        }
    }

    fn surface(&self) -> Option<Surface> {
        self.doc.surface(self.work_plane.as_ref()?).ok()
    }

    /// Tells every view what there is to draw on, after any change to it.
    pub fn sync_work_plane(&mut self) {
        if self.work_plane.is_some() && self.surface().is_none() {
            // What it belonged to has gone.
            self.work_plane = None;
            if let Some(crate::tool::Tool::ModelLine(tool)) = &mut self.tool {
                tool.escape();
                tool.plane = None;
            }
            if let Some(crate::tool::Tool::Text(tool)) = &mut self.tool {
                tool.plane = None;
            }
        }
        let surface = self.surface();
        let name = |p: &WorkPlane| self.doc.plane_name(p);
        let shown = surface.filter(|_| self.show_plane).map(|surface| Shown {
            surface,
            name: self.work_plane.as_ref().map(name).unwrap_or_default(),
        });
        for plan in self.plans.values_mut() {
            let own = WorkPlane::Level(plan.level());
            let own = self.doc.surface(&own).ok().map(|surface| Shown {
                surface,
                name: self.doc.plane_name(&own),
            });
            let own = own.filter(|_| self.show_plane && self.work_plane.is_none());
            plan.work = shown.clone().or(own);
        }
        // The 3D view shows it across as much as there is to see.
        let scene = &self.view.scene;
        let middle = scene.place(scene.centre());
        let reach = f64::from(scene.radius()) * 1000.0;
        // Until one is set, it draws on the lowest level.
        let lowest = self.doc.levels().first().map(|l| WorkPlane::Level(*l));
        let lowest = lowest.and_then(|l| self.doc.surface(&l).ok());
        let in_space = surface.or(lowest).filter(|_| self.show_plane);
        let grid = in_space.map(|s| Arc::new(grid_in_space(s, middle, reach.max(5000.0))));
        if grid != self.view.plane_grid {
            self.view.plane_grid = grid;
        }
        let viewer = Panel::Elevation(Source::WorkPlane);
        if surface.is_none_or(|s| s.is_flat()) && self.dock.is_open(viewer) {
            self.dock.close(viewer);
            self.elevations.remove(&Source::WorkPlane);
        }
        let (model, doc) = (&self.model, &self.doc);
        for (source, elevation) in &mut self.elevations {
            elevation.work = shown.clone();
            if *source == Source::WorkPlane && elevation.surface != surface {
                elevation.surface = surface;
                let model = self.partial.get(source).map_or(model, |(m, _)| m);
                elevation.refresh(doc, model);
            }
        }
    }

    /// Opens a view straight at the work plane, or closes it.
    pub fn toggle_viewer(&mut self) {
        let viewer = Panel::Elevation(Source::WorkPlane);
        if self.dock.is_visible(viewer) {
            self.dock.close(viewer);
            self.sync_views();
            return;
        }
        match self.surface() {
            Some(Surface::Upright(_)) => {
                self.dock.open(viewer);
                self.sync_views();
            }
            // Looking straight down at one is what a plan does.
            Some(Surface::Flat(height)) => {
                let levels = self.doc.levels().into_iter();
                let levels = levels.filter_map(|id| Some((id, self.doc.elevation(id).ok()?)));
                let gap = |z: f64| {
                    if z > height + 1.0 {
                        f64::MAX
                    } else {
                        height - z
                    }
                };
                let below = levels.min_by(|a, b| gap(a.1).total_cmp(&gap(b.1)));
                if let Some((level, _)) = below {
                    self.open_plan_for(Category::Floors, level);
                }
            }
            None => {
                self.notice =
                    Some("Set a work plane first. Until then, each plan is its own.".into());
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Pick(Option<WorkPlane>, String);

impl fmt::Display for Pick {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.1)
    }
}

fn pick_of(doc: &Document, plane: Option<WorkPlane>) -> Pick {
    let name = plane.map(|p| doc.plane_name(&p));
    Pick(
        plane,
        name.unwrap_or_else(|| "The level of each plan".into()),
    )
}

pub fn view<'a>(doc: &'a Document, draft: &'a Draft) -> Element<'a, Message> {
    let faint = |label: &'static str| text(label).size(TEXT_SIZE).style(text::secondary);
    let mut all = vec![pick_of(doc, None)];
    all.extend(doc.work_planes().into_iter().map(|p| pick_of(doc, Some(p))));
    let chosen = pick_of(doc, draft.chosen);
    if !all.contains(&chosen) {
        all.push(chosen.clone());
    }
    let planes = pick_list(all, Some(chosen), |p: Pick| Message::Choose(p.0))
        .text_size(TEXT_SIZE)
        .padding([4, 8])
        .width(Fill);
    let follows = matches!(
        draft.chosen,
        Some(WorkPlane::Level(_) | WorkPlane::Datum(_))
    );
    let moves = draft.chosen.is_some() && draft.lines > 0;
    let problem = draft.problem.as_ref();
    let body = column![
        title("Work Plane", Some(Message::Cancel), Some(Message::Help)),
        row![
            faint("Now").width(60),
            text(pick_of(doc, draft.current).1).size(TEXT_SIZE),
        ],
        row![faint("Draw on").width(60), planes].align_y(Center),
        row![
            action("Pick in a view…", Some(Message::Pick)),
            action("Stop following it", follows.then_some(Message::Detach)),
            action(
                "Move selection onto it",
                moves.then_some(Message::MoveLines)
            ),
        ]
        .spacing(8),
        faint(
            "Pick a level, grid, reference plane or section, the face of a wall, the top of a \
             floor, or a model line to use the plane it lies on.",
        ),
    ]
    .push(problem.map(|p| text(p).size(TEXT_SIZE).style(text::danger)))
    .push(space().height(Fill))
    .push(
        row![
            space().width(Fill),
            cancel("Cancel", Message::Cancel),
            main("OK", Some(Message::Apply)),
        ]
        .spacing(8),
    );
    body.spacing(12).into()
}

/// How far apart the lines of the grid are, where a pixel is `scale` long.
fn spacing(scale: f64) -> f64 {
    let steps = [100.0, 250.0, 500.0, 1000.0, 2500.0, 5000.0, 10_000.0];
    let wide = |step: &f64| step / scale >= NEAREST;
    steps
        .into_iter()
        .find(wide)
        .unwrap_or_else(|| 10_000.0 * (NEAREST * scale / 10_000.0).ceil())
}

/// The grid between two corners, with its name in the first.
fn draw_grid(frame: &mut Frame, name: &str, [low, high]: [Point2; 2], view: Transform) {
    let size = frame.size();
    let step = spacing(view.scale());
    let down = |v: f64| (v / step).floor() * step;
    let up = |v: f64| (v / step).ceil() * step;
    let (low, high) = (
        Point2::new(down(low.x), down(low.y)),
        Point2::new(up(high.x), up(high.y)),
    );
    let screen = |x, y| view.to_screen(Point2::new(x, y), size);
    let (a, b) = (screen(low.x, high.y), screen(high.x, low.y));
    let area = iced::Rectangle::new(a, iced::Size::new(b.x - a.x, b.y - a.y));
    frame.fill_rectangle(area.position(), area.size(), tone(ACCENT.scale_alpha(0.07)));
    let lines = Path::new(|path| {
        for i in 0..=((high.x - low.x) / step).round() as u32 {
            let x = low.x + step * f64::from(i);
            path.move_to(screen(x, low.y));
            path.line_to(screen(x, high.y));
        }
        for i in 0..=((high.y - low.y) / step).round() as u32 {
            let y = low.y + step * f64::from(i);
            path.move_to(screen(low.x, y));
            path.line_to(screen(high.x, y));
        }
    });
    frame.stroke(&lines, stroke(ACCENT.scale_alpha(0.3), 1.0));
    frame.stroke(
        &Path::rectangle(area.position(), area.size()),
        stroke(ACCENT, 1.5),
    );
    write(frame, name, a - iced::Vector::new(0.0, 17.0));
}

fn write(frame: &mut Frame, name: &str, at: Point) {
    frame.fill_text(Text {
        content: name.into(),
        position: at,
        color: tone(ACCENT),
        size: 11.0.into(),
        align_y: alignment::Vertical::Top,
        ..Text::default()
    });
}

/// The plane seen edge on.
fn draw_edge(frame: &mut Frame, name: &str, a: Point, b: Point) {
    let line = Path::line(a, b);
    frame.stroke(&line, stroke(ACCENT.scale_alpha(0.25), 7.0));
    frame.stroke(&line, stroke(ACCENT, 1.0));
    write(frame, name, a + iced::Vector::new(8.0, 6.0));
}

/// A grid of lines in space on a surface, about some middle and as far each
/// way as `reach`, as pairs of points in plan and by elevation. The edges
/// come first.
pub fn grid_in_space(surface: Surface, middle: [f64; 3], reach: f64) -> Vec<[(Point2, f64); 2]> {
    // About twenty lines each way, at a round spacing.
    let rough = (reach * 2.0 / 20.0).max(1.0);
    let ten = 10f64.powf(rough.log10().floor());
    let step = [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|m| m * ten)
        .find(|s| *s >= rough);
    let step = step.unwrap_or(rough);
    let centre = surface.nearest(Point2::new(middle[0], middle[1]), middle[2]);
    let down = |v: f64| (v / step).floor() * step;
    let up = |v: f64| (v / step).ceil() * step;
    let low = Point2::new(down(centre.x - reach), down(centre.y - reach));
    let high = Point2::new(up(centre.x + reach), up(centre.y + reach));
    let at = |x, y| surface.locate(Point2::new(x, y));
    let mut lines = vec![
        [at(low.x, low.y), at(high.x, low.y)],
        [at(high.x, low.y), at(high.x, high.y)],
        [at(high.x, high.y), at(low.x, high.y)],
        [at(low.x, high.y), at(low.x, low.y)],
    ];
    let across = ((high.x - low.x) / step).round() as u32;
    let up_to = ((high.y - low.y) / step).round() as u32;
    for i in 1..across {
        let x = low.x + step * f64::from(i);
        lines.push([at(x, low.y), at(x, high.y)]);
    }
    for i in 1..up_to {
        let y = low.y + step * f64::from(i);
        lines.push([at(low.x, y), at(high.x, y)]);
    }
    lines
}

impl Shown {
    /// As a plan shows it, where what is built lies between some corners.
    pub fn draw_in_plan(&self, frame: &mut Frame, within: [Point2; 2], view: Transform) {
        match self.surface {
            Surface::Flat(_) => draw_grid(frame, &self.name, within, view),
            Surface::Upright(line) => {
                let (size, length) = (frame.size(), line.length());
                let reach = Line2::new(within[0], within[1]).length();
                let ends = [-reach, length + reach].map(|d| view.to_screen(line.at(d), size));
                draw_edge(frame, "", ends[0], ends[1]);
                write(
                    frame,
                    &self.name,
                    view.to_screen(line.start, size) + iced::Vector::new(8.0, 6.0),
                );
            }
        }
    }

    /// The same for an upright view.
    pub fn draw_in_upright(
        &self,
        frame: &mut Frame,
        plane: &paramaxis_tools::Plane,
        within: [Point2; 2],
        view: Transform,
    ) {
        let size = frame.size();
        match self.surface {
            Surface::Flat(z) => {
                let y = view.to_screen(Point2::new(0.0, z), size).y;
                draw_edge(
                    frame,
                    &self.name,
                    Point::new(0.0, y),
                    Point::new(size.width, y),
                );
            }
            Surface::Upright(line) if plane.meets(line, 0.0).is_some() => {
                draw_grid(frame, &self.name, within, view);
            }
            Surface::Upright(line) => {
                let x = plane.across(line.start);
                let x = view.to_screen(Point2::new(x, 0.0), size).x;
                draw_edge(
                    frame,
                    &self.name,
                    Point::new(x, 0.0),
                    Point::new(x, size.height),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grid_in_space_lies_on_its_plane() {
        let wall = Line2::new(Point2::new(0.0, 0.0), Point2::new(0.0, 8000.0));
        let grid = grid_in_space(Surface::Upright(wall), [500.0, 4000.0, 1500.0], 5000.0);
        // Upright along x = 0, at round spacings, edges first.
        assert!(grid.iter().flatten().all(|(p, _)| p.x.abs() < 1e-9));
        let heights: Vec<_> = grid.iter().flatten().map(|(_, z)| *z).collect();
        assert!(
            heights.iter().all(|z| (z / 500.0).fract().abs() < 1e-9),
            "{heights:?}"
        );
        assert!(
            grid.len() >= 4 + 2 * 18 && grid.len() <= 4 + 2 * 24,
            "{}",
            grid.len()
        );
    }
}
