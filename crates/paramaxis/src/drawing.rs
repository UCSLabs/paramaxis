//! Drawings as lines, fills and text, in millimetres on paper. The same ones
//! go on the screen and into PDFs.

use glam::Vec3;
use iced::Color;
use paramaxis_core::{
    BuildingModel, Category, Document, ElementId, Facing, Line2, Placed, Point2, ScheduleRow,
    Sheet, Side, Viewport,
};
use paramaxis_tools::{Plane, cut_faces, depths, extent};
use paramaxis_view::{Scene, Viewpoint};

use crate::plan::{CUT_FILL, FAINT, INK, Plan};
use crate::schedule;

/// Height of ordinary writing.
pub const TEXT: f64 = 2.5;
/// Widths of pens.
pub const THIN: f64 = 0.13;
pub const MEDIUM: f64 = 0.25;
pub const THICK: f64 = 0.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Centre,
    Right,
}

#[derive(Debug, Clone)]
pub enum Item {
    Line {
        points: Vec<Point2>,
        closed: bool,
        width: f64,
        color: Color,
        dashed: bool,
    },
    /// Loops inside others are holes.
    Fill {
        loops: Vec<Vec<Point2>>,
        color: Color,
    },
    Text {
        /// The middle of its height.
        at: Point2,
        /// Anticlockwise, in radians.
        angle: f64,
        /// Of its capitals.
        height: f64,
        text: String,
        color: Color,
        align: Align,
    },
}

#[derive(Debug, Clone, Default)]
pub struct Drawing {
    pub items: Vec<Item>,
    /// What each item is part of, which CAD files keep.
    layers: Vec<&'static str>,
    /// What is added from now on is part of.
    pub layer: &'static str,
}

pub fn p(x: f64, y: f64) -> Point2 {
    Point2::new(x, y)
}

impl Drawing {
    /// An empty one that starts on a layer.
    pub fn on(layer: &'static str) -> Self {
        Self {
            layer,
            ..Default::default()
        }
    }

    pub fn push(&mut self, item: Item) {
        self.items.push(item);
        self.layers.push(self.layer);
    }

    pub fn append(&mut self, other: Self) {
        self.items.extend(other.items);
        self.layers.extend(other.layers);
    }

    /// The layer of each item, which is 0 where none was given.
    pub fn layers(&self) -> impl Iterator<Item = &'static str> {
        let named = |l: &&'static str| if l.is_empty() { "0" } else { *l };
        self.layers.iter().map(named)
    }

    pub fn line(&mut self, points: Vec<Point2>, width: f64, color: Color) {
        self.push(Item::Line {
            points,
            closed: false,
            width,
            color,
            dashed: false,
        });
    }

    pub fn dashed(&mut self, points: Vec<Point2>, width: f64, color: Color) {
        self.push(Item::Line {
            points,
            closed: false,
            width,
            color,
            dashed: true,
        });
    }

    pub fn outline(&mut self, points: Vec<Point2>, width: f64, color: Color) {
        self.push(Item::Line {
            points,
            closed: true,
            width,
            color,
            dashed: false,
        });
    }

    pub fn fill(&mut self, loops: Vec<Vec<Point2>>, color: Color) {
        self.push(Item::Fill { loops, color });
    }

    pub fn text(&mut self, at: Point2, height: f64, text: &str, color: Color, align: Align) {
        self.push(Item::Text {
            at,
            angle: 0.0,
            height,
            text: text.into(),
            color,
            align,
        });
    }

    pub fn circle(&mut self, at: Point2, radius: f64, width: f64, color: Color) {
        self.outline(circle(at, radius), width, color);
    }

    /// The bottom left and top right corners of everything in it.
    pub fn bounds(&self) -> Option<(Point2, Point2)> {
        let mut bounds: Option<(Point2, Point2)> = None;
        let mut take = |q: Point2| {
            let (a, b) = bounds.unwrap_or((q, q));
            bounds = Some((p(a.x.min(q.x), a.y.min(q.y)), p(b.x.max(q.x), b.y.max(q.y))));
        };
        for item in &self.items {
            match item {
                Item::Line { points, .. } => points.iter().copied().for_each(&mut take),
                Item::Fill { loops, .. } => loops.iter().flatten().copied().for_each(&mut take),
                Item::Text {
                    at,
                    height,
                    text,
                    align,
                    angle,
                    ..
                } => {
                    let width = width_of(text, *height);
                    let left = match align {
                        Align::Left => 0.0,
                        Align::Centre => -width / 2.0,
                        Align::Right => -width,
                    };
                    let (sin, cos) = angle.sin_cos();
                    for x in [left, left + width] {
                        for y in [-height / 2.0, height / 2.0] {
                            take(p(at.x + x * cos - y * sin, at.y + x * sin + y * cos));
                        }
                    }
                }
            }
        }
        bounds
    }

    pub fn shift(&mut self, x: f64, y: f64) {
        let shifted = |q: &mut Point2| *q = p(q.x + x, q.y + y);
        for item in &mut self.items {
            match item {
                Item::Line { points, .. } => points.iter_mut().for_each(shifted),
                Item::Fill { loops, .. } => loops.iter_mut().flatten().for_each(shifted),
                Item::Text { at, .. } => shifted(at),
            }
        }
    }
}

pub fn circle(at: Point2, radius: f64) -> Vec<Point2> {
    let corner = |i| {
        let (sin, cos) = (std::f64::consts::TAU * f64::from(i) / 48.0).sin_cos();
        p(at.x + radius * cos, at.y + radius * sin)
    };
    (0..48).map(corner).collect()
}

/// How wide text is when its capitals are a certain height.
pub fn width_of(text: &str, height: f64) -> f64 {
    let units: u32 = text.chars().map(|c| u32::from(crate::pdf::width(c))).sum();
    f64::from(units) / 1000.0 * height / crate::pdf::CAPITALS
}

/// Draws whatever a viewport looks at, on paper but not yet in place on it.
pub fn of(
    doc: &Document,
    model: &BuildingModel,
    scene: &Scene,
    sheet: &Sheet,
    viewport: &Viewport,
) -> Drawing {
    let scale = f64::from(viewport.scale);
    let side = match viewport.view {
        Placed::Elevation(facing) => Some(Some(Side::Facing(facing))),
        Placed::Section(id) => Some(Some(Side::Section(id))),
        Placed::Model => Some(None),
        _ => None,
    };
    let hidden = side.map(|s| doc.hidden_on(s)).unwrap_or_default();
    let without = (!hidden.is_empty()).then(|| {
        let (model, gone) = model.hiding(doc, &hidden);
        let scene = scene.updated(&model, &gone);
        (model, scene)
    });
    let (model, scene) = without.as_ref().map_or((model, scene), |(m, s)| (m, s));
    match viewport.view {
        Placed::Plan(view) => {
            // As it is in the phase that the plan shows.
            let moment = doc.moment_of(view);
            let own = moment.map(|_| BuildingModel::at(doc, moment));
            let plan = Plan::new(doc, own.as_ref().unwrap_or(model), view);
            plan.map(|plan| plan.drawing()).unwrap_or_default()
        }
        Placed::Elevation(facing) => elevation(doc, model, scene, scale, Source::Facing(facing)),
        Placed::Section(id) => elevation(doc, model, scene, scale, Source::Section(id)),
        Placed::Schedule(id) => table(doc, model, id),
        Placed::Model => isometric(scene, scale),
        Placed::Keynotes => keynotes(doc, sheet),
    }
}

/// The name that goes under a viewport, and its scale if it has one.
pub fn title(doc: &Document, viewport: &Viewport) -> (String, Option<u32>) {
    let name = |id| doc.name(id).unwrap_or_default().to_string();
    let scale = Some(viewport.scale);
    match viewport.view {
        Placed::Plan(id) => (
            crate::dock::Panel::Plan(id).title(doc),
            doc.view_scale(id).ok(),
        ),
        Placed::Elevation(facing) => (format!("{} Elevation", facing.name()), scale),
        Placed::Section(id) => (name(id), scale),
        Placed::Schedule(id) => (name(id), None),
        Placed::Model => ("Isometric".into(), None),
        Placed::Keynotes => ("Keynotes".into(), None),
    }
}

enum Source {
    Facing(Facing),
    Section(ElementId),
}

fn elevation(
    doc: &Document,
    model: &BuildingModel,
    scene: &Scene,
    scale: f64,
    source: Source,
) -> Drawing {
    let mut drawing = Drawing::default();
    let (plane, range, crop) = match source {
        Source::Facing(facing) => {
            let plane = Plane::facing(facing);
            let (near, far) = depths(model, &plane).unwrap_or((0.0, 1.0));
            (plane, (near - 10.0, far - near + 20.0), None)
        }
        Source::Section(id) => {
            let Ok((line, depth)) = doc.section_cut(id) else {
                return drawing;
            };
            (Plane::section(line), (0.0, depth), Some(line.length()))
        }
    };
    let Some([(left, right), (bottom, top)]) = extent(model, &plane) else {
        return drawing;
    };
    let (left, right) = match crop {
        Some(length) => (0.0, length),
        None => (left, right),
    };
    let paper = |x: f64, z: f64| p(x / scale, z / scale);

    let (fx, fy) = plane.forward();
    let lines = scene.outline(&Viewpoint {
        origin: scene.locate(plane.point(0.0, range.0), 0.0),
        forward: Vec3::new(fx as f32, fy as f32, 0.0),
        up: Vec3::Z,
        depth: (range.1 / 1000.0) as f32,
        crop: crop.map(|length| (0.0, (length / 1000.0) as f32)),
    });
    drawing.layer = "Outlines";
    for [a, b] in lines {
        let ends = [a, b].map(|q| paper(f64::from(q.x) * 1000.0, f64::from(q.y) * 1000.0));
        drawing.line(ends.to_vec(), THIN, INK);
    }
    if crop.is_some() {
        let faces = cut_faces(model, &plane);
        let shown = faces.iter().filter_map(|f| {
            let clip = |(x, z): &(f64, f64)| paper(x.clamp(left, right), *z);
            let outline: Vec<_> = f.outline.iter().map(clip).collect();
            let wide = outline.iter().any(|q| (q.x - outline[0].x).abs() > 1e-6);
            wide.then_some(outline)
        });
        let shown: Vec<_> = shown.collect();
        drawing.layer = "Cut";
        // Outlines go under the fills, so what is joined reads as one.
        for outline in &shown {
            drawing.outline(outline.clone(), THICK, INK);
        }
        for outline in shown {
            drawing.fill(vec![outline], CUT_FILL);
        }
    }

    let margin = 12.0;
    let (from, to) = (left / scale - margin, right / scale + margin);
    drawing.layer = Category::Levels.name();
    for level in doc.levels() {
        let height = doc.elevation(level).unwrap_or_default();
        let y = height / scale;
        drawing.dashed(vec![p(from, y), p(to, y)], THIN, FAINT);
        let name = doc.name(level).unwrap_or_default();
        drawing.text(p(to + 1.5, y + 1.8), TEXT, name, INK, Align::Left);
        let shown = crate::properties::number(height, "");
        drawing.text(p(to + 1.5, y - 1.8), TEXT * 0.8, &shown, INK, Align::Left);
    }
    drawing.layer = Category::Grids.name();
    for (id, line) in doc.grids() {
        // Only grids seen end on are a single line here.
        let (dx, dy) = line.direction_at(0.0);
        let x = plane.across(line.start);
        if (dx * fx + dy * fy).abs() < 0.9999 || x < left - 1.0 || x > right + 1.0 {
            continue;
        }
        let (x, high) = (x / scale, top / scale + margin);
        drawing.dashed(vec![p(x, bottom / scale - 5.0), p(x, high)], THIN, FAINT);
        let bubble = p(x, high + 4.0);
        drawing.circle(bubble, 4.0, MEDIUM, INK);
        let name = doc.name(id).unwrap_or_default();
        drawing.text(bubble, TEXT, name, INK, Align::Centre);
    }
    let side = match source {
        Source::Facing(facing) => Side::Facing(facing),
        Source::Section(id) => Side::Section(id),
    };
    for (_, category, drawn) in doc.drawn_on(side) {
        drawing.layer = category.name();
        crate::plan::Mark::Drawn(category, drawn).add_to(&mut drawing, scale, INK);
    }
    drawing
}

/// Every keynote in use on a sheet, with what it stands for.
fn keynotes(doc: &Document, sheet: &Sheet) -> Drawing {
    let mut drawing = Drawing::on(Category::Tags.name());
    let views: Vec<_> = sheet.viewports.iter().map(|v| v.view).collect();
    let used = doc.keynotes_on(&views);
    let widest = used
        .iter()
        .map(|(key, _)| width_of(key, TEXT))
        .fold(8.0, f64::max);
    for (i, (key, says)) in used.iter().enumerate() {
        let y = -6.0 * i as f64;
        drawing.text(p(0.0, y), TEXT, key, INK, Align::Left);
        drawing.text(p(widest + 4.0, y), TEXT, says, INK, Align::Left);
    }
    drawing
}

/// The whole model from the south east and above.
fn isometric(scene: &Scene, scale: f64) -> Drawing {
    let mut drawing = Drawing::on("Outlines");
    let forward = Vec3::new(-1.0, 1.0, -1.0).normalize();
    let reach = scene.radius() * 2.0 + 1.0;
    let lines = scene.outline(&Viewpoint {
        origin: scene.centre() - forward * reach,
        forward,
        up: forward.cross(Vec3::Z).cross(forward).normalize(),
        depth: reach * 3.0,
        crop: None,
    });
    for line in lines {
        let ends = line.map(|q| {
            let paper = |v: f32| f64::from(v) * 1000.0 / scale;
            p(paper(q.x), paper(q.y))
        });
        drawing.line(ends.to_vec(), THIN, INK);
    }
    drawing
}

/// A schedule as a table, with each column as wide as it needs to be.
fn table(doc: &Document, model: &BuildingModel, id: ElementId) -> Drawing {
    const ROW: f64 = 6.0;
    const GAP: f64 = 2.0;
    let mut drawing = Drawing::on("Schedules");
    let (Ok(schedule), Ok(rows)) = (doc.schedule(id), doc.schedule_rows(id, model)) else {
        return drawing;
    };
    let columns = schedule::columns(doc, schedule);
    let mut cells: Vec<Vec<String>> = vec![columns.iter().map(|c| c.heading.clone()).collect()];
    let mut colors = vec![vec![None; columns.len()]];
    for row in &rows {
        colors.push(schedule::highlights(doc, model, schedule, row));
        cells.push(match row {
            ScheduleRow::Header(title) => vec![title.clone()],
            _ => schedule::cells(doc, model, schedule, row),
        });
    }
    let widths: Vec<f64> = (0..columns.len())
        .map(|i| {
            let shown = cells.iter().filter(|row| row.len() == columns.len());
            let widest = shown.map(|row| width_of(&row[i], TEXT));
            widest.fold(10.0, f64::max) + GAP * 2.0
        })
        .collect();
    let total: f64 = widths.iter().sum();
    let mut y = 0.0;
    drawing.text(
        p(0.0, ROW * 0.8),
        TEXT * 1.3,
        &schedule.name,
        INK,
        Align::Left,
    );
    for (n, row) in cells.iter().enumerate() {
        let mut x = 0.0;
        for (i, shown) in row.iter().enumerate() {
            // A heading has one cell, however many columns there are.
            let whole = row.len() != columns.len();
            let width = if whole { total } else { widths[i] };
            let color = colors[n].get(i).copied().flatten();
            if let Some(c) = color.filter(|_| !whole) {
                let cell = vec![
                    p(x, y - ROW),
                    p(x + width, y - ROW),
                    p(x + width, y),
                    p(x, y),
                ];
                drawing.fill(vec![cell], Color::from_rgb8(c.r, c.g, c.b));
            }
            let (at, align) = if !whole && columns[i].is_number {
                (x + width - GAP, Align::Right)
            } else {
                (x + GAP, Align::Left)
            };
            drawing.text(p(at, y - ROW / 2.0), TEXT, shown, INK, align);
            x += width;
        }
        let pen = if n == 0 { MEDIUM } else { THIN };
        y -= ROW;
        drawing.line(vec![p(0.0, y), p(total, y)], pen, INK);
    }
    drawing.outline(
        vec![p(0.0, 0.0), p(total, 0.0), p(total, y), p(0.0, y)],
        MEDIUM,
        INK,
    );
    let mut x = 0.0;
    for width in &widths[..widths.len().saturating_sub(1)] {
        x += width;
        drawing.line(vec![p(x, 0.0), p(x, y)], THIN, INK);
    }
    drawing
}

/// A line, straight or curved, on paper.
pub fn on_paper(line: Line2, scale: f64) -> Vec<Point2> {
    let points = line.points().into_iter();
    points.map(|q| p(q.x / scale, q.y / scale)).collect()
}

/// Whether a category is drawn as a round tag.
pub fn is_round(category: Category) -> bool {
    category == Category::Doors
}
