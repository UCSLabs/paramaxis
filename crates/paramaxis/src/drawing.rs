//! Drawings as lines, fills, text and pictures, in millimetres on paper. The same ones
//! go on the screen and into PDFs.

use std::f64::consts::{FRAC_PI_2, PI};
use std::sync::Arc;

use glam::Vec3;
use iced::Color;
use paramaxis_core::{
    BuildingModel, Category, CategoryKind, CellAlign, CropFrame, Dashes, Document, EdgeView,
    ElementId, Facing, Graphics, GridName, Hatch, Lettering, Line2, Loop, Patterns, Pens, Placed,
    Point2, SchedulePart, ScheduleRow, Sheet, Side, Sight, Sizes, Upright, Viewport, VisualStyle,
    is_inside,
};
use paramaxis_tools::{Plane, depths, extent, stepped_faces, stepped_layers};
use paramaxis_view::{Camera, FlatView, Lines, Projection, Ruled, Scene, Shot, Viewpoint};

use crate::linework::Linework;
use crate::plan::{CUT_FILL, FAINT, INK, Plan};
use crate::plan_shadows::Cast;
use crate::schedule;

/// Height of ordinary writing.
pub const TEXT: f64 = 2.5;
/// Widths of pens.
pub const HAIR: f64 = 0.09;
/// Lines nearer to each other than this print as one.
const CLOSEST: f64 = 0.25;
pub const THIN: f64 = 0.13;
pub const MEDIUM: f64 = 0.25;
pub const THICK: f64 = 0.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Centre,
    Right,
}

/// Pixels from the top left, with how solid each is.
pub struct Picture {
    pub size: (u32, u32),
    /// Which the screen keeps it by.
    pub handle: iced::widget::image::Handle,
    /// The same for a dark screen, if white would be wrong there.
    pub dark: Option<iced::widget::image::Handle>,
}

impl Picture {
    /// Red, green, blue and solidity of each.
    pub fn pixels(&self) -> &[u8] {
        pixels_of(&self.handle)
    }
}

fn pixels_of(handle: &iced::widget::image::Handle) -> &[u8] {
    match handle {
        iced::widget::image::Handle::Rgba { pixels, .. } => pixels,
        _ => &[],
    }
}

impl Picture {
    /// It with everything outside an outline made clear, between its corners.
    fn masked(&self, [low, high]: [Point2; 2], shape: &[Point2]) -> Self {
        let (w, h) = self.size;
        let across = |x: f64| (x - low.x) / (high.x - low.x) * f64::from(w);
        let rows: Vec<Vec<f64>> = (0..h)
            .map(|j| {
                let y = high.y - (f64::from(j) + 0.5) / f64::from(h) * (high.y - low.y);
                let next = shape.iter().cycle().skip(1);
                let sides = shape.iter().zip(next);
                let sides = sides.filter(|(a, b)| (a.y > y) != (b.y > y));
                let crossed = sides.map(|(a, b)| a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y));
                let mut crossed: Vec<_> = crossed.map(across).collect();
                crossed.sort_by(f64::total_cmp);
                crossed
            })
            .collect();
        let masked = |of: &iced::widget::image::Handle| {
            let mut pixels = pixels_of(of).to_vec();
            let wide = (w as usize * 4).max(1);
            for (row, crossed) in pixels.chunks_exact_mut(wide).zip(&rows) {
                for (i, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let x = i as f64 + 0.5;
                    if crossed.iter().filter(|c| **c < x).count() % 2 == 0 {
                        pixel[3] = 0;
                    }
                }
            }
            iced::widget::image::Handle::from_rgba(w, h, pixels)
        };
        Self {
            size: self.size,
            handle: masked(&self.handle),
            dark: self.dark.as_ref().map(masked),
        }
    }

    /// What it looks like turned about the origin, and the corners of that, from
    /// those that it has. What was beyond its edges is clear.
    fn turned(&self, [low, high]: [Point2; 2], by: f64) -> (Self, [Point2; 2]) {
        let (sin, cos) = by.sin_cos();
        let ends = [low, p(high.x, low.y), high, p(low.x, high.y)];
        let ends = ends.map(|q| p(q.x * cos - q.y * sin, q.x * sin + q.y * cos));
        let fold = |of: fn(&Point2) -> f64| {
            let all = ends.iter().map(of);
            all.fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)))
        };
        let ((left, right), (bottom, top)) = (fold(|q| q.x), fold(|q| q.y));
        let (w, h) = self.size;
        let fine = f64::from(w) / (high.x - low.x).max(1e-9);
        let size = [right - left, top - bottom].map(|v| (v * fine).round().clamp(1.0, 16_000.0));
        let (wide, tall) = (size[0] as u32, size[1] as u32);
        let sampled = |of: &iced::widget::image::Handle| {
            let from = pixels_of(of);
            let at = |x: i64, y: i64| -> [f64; 4] {
                if x < 0 || y < 0 || x >= i64::from(w) || y >= i64::from(h) {
                    return [0.0; 4];
                }
                let i = (y as usize * w as usize + x as usize) * 4;
                from.get(i..i + 4)
                    .map_or([0.0; 4], |c| [c[0], c[1], c[2], c[3]].map(f64::from))
            };
            let mut pixels = Vec::with_capacity(wide as usize * tall as usize * 4);
            for j in 0..tall {
                for i in 0..wide {
                    let x = left + (f64::from(i) + 0.5) / f64::from(wide) * (right - left);
                    let y = top - (f64::from(j) + 0.5) / f64::from(tall) * (top - bottom);
                    let (x, y) = (x * cos + y * sin, y * cos - x * sin);
                    // Between the middles of the four nearest.
                    let x = (x - low.x) / (high.x - low.x) * f64::from(w) - 0.5;
                    let y = (high.y - y) / (high.y - low.y) * f64::from(h) - 0.5;
                    let (a, b) = (x.floor(), y.floor());
                    let (u, v) = (x - a, y - b);
                    let (a, b) = (a as i64, b as i64);
                    let parts = [
                        (at(a, b), (1.0 - u) * (1.0 - v)),
                        (at(a + 1, b), u * (1.0 - v)),
                        (at(a, b + 1), (1.0 - u) * v),
                        (at(a + 1, b + 1), u * v),
                    ];
                    let solid: f64 = parts.iter().map(|(c, s)| c[3] * s).sum();
                    for k in 0..3 {
                        let sum: f64 = parts.iter().map(|(c, s)| c[k] * c[3] * s).sum();
                        pixels.push((sum / solid.max(1e-9)).round().min(255.0) as u8);
                    }
                    pixels.push(solid.round().min(255.0) as u8);
                }
            }
            iced::widget::image::Handle::from_rgba(wide, tall, pixels)
        };
        let shown = Self {
            size: (wide, tall),
            handle: sampled(&self.handle),
            dark: self.dark.as_ref().map(sampled),
        };
        (shown, [p(left, bottom), p(right, top)])
    }
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({:?})", self.size)
    }
}

#[derive(Debug, Clone)]
pub enum Item {
    /// Under everything else, between two corners.
    Picture {
        low: Point2,
        high: Point2,
        /// Corners of what is in it, which can have nothing round it but shadows.
        within: [Point2; 2],
        /// Over what comes before it, rather than under everything.
        over: bool,
        picture: Arc<Picture>,
    },
    Line {
        points: Vec<Point2>,
        closed: bool,
        width: f64,
        color: Color,
        pattern: Dashes,
    },
    /// Lines all alike, which fill something in.
    Hatch {
        lines: Vec<[Point2; 2]>,
        /// How far apart they are.
        spacing: f64,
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
        /// Any line under it is drawn apart.
        look: Lettering,
    },
}

#[derive(Debug, Clone, Default)]
pub struct Drawing {
    pub items: Vec<Item>,
    /// What each item is part of, which CAD files keep.
    layers: Vec<&'static str>,
    /// What is added from now on is part of.
    pub layer: &'static str,
    /// What draws the lines added from now on, whatever is usual for them.
    pub pen: Pen,
    /// Where grids, levels and the edges of what is shown are, across and up,
    /// for lining it up on a sheet.
    pub marks: [Vec<f64>; 2],
    /// The dimension that each item is part of, by its place among
    /// `dimensions`, which CAD files keep as one.
    parts: Vec<Option<usize>>,
    /// What is added from now on is part of.
    pub part: Option<usize>,
    pub dimensions: Vec<PaperDimension>,
}

/// One length of a dimension, on paper, as CAD files have it.
#[derive(Debug, Clone, PartialEq)]
pub struct PaperDimension {
    /// What it measures between.
    pub ends: [Point2; 2],
    /// Where its line is, at those ends.
    pub line: [Point2; 2],
    pub text: String,
    /// How long it is in life, in millimetres.
    pub length: f64,
}

impl PaperDimension {
    fn each_point(&mut self, mut change: impl FnMut(&mut Point2)) {
        self.ends
            .iter_mut()
            .chain(&mut self.line)
            .for_each(&mut change);
    }
}

/// How a view says that something is drawn, as far as it does.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Pen {
    pub width: Option<f64>,
    pub pattern: Option<Dashes>,
}

impl Pen {
    pub fn of(graphics: &Graphics, pens: &Pens, kind: CategoryKind, is_cut: bool) -> Self {
        Self {
            width: pens.width(graphics, kind, is_cut),
            pattern: graphics.pattern.map(|p| pens.dashes(p)),
        }
    }

    /// The same for an edge of a region, where that says otherwise.
    pub fn with(self, edge: &paramaxis_core::DrawnEdge) -> Self {
        Self {
            width: edge.width.or(self.width),
            pattern: edge.pattern.or(self.pattern),
        }
    }

    /// For an outline with half its width under what it goes round.
    pub fn covered(self) -> Self {
        Self {
            width: self.width.map(|w| w * 2.0),
            ..self
        }
    }
}

/// Whether something is wide enough for lines in it to be told apart. `paper` is
/// how many millimetres there each one on paper stands for.
pub fn has_room(outline: &[Point2], paper: f64) -> bool {
    let next = outline.iter().cycle().skip(1);
    let sides = outline.iter().zip(next);
    let (around, twice) = sides.fold((0.0, 0.0), |(around, twice), (a, b)| {
        let side = (b.x - a.x).hypot(b.y - a.y);
        let o = outline[0];
        let area = (a.x - o.x) * (b.y - o.y) - (b.x - o.x) * (a.y - o.y);
        (around + side, twice + area)
    });
    twice.abs() > around * 0.6 * paper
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

    /// One of nothing but a picture, so many millimetres across and up.
    pub fn picture(picture: Arc<Picture>, (w, h): (f64, f64)) -> Self {
        let mut drawing = Self::on("Pictures");
        let (low, high) = (p(0.0, 0.0), p(w, h));
        drawing.push(Item::Picture {
            low,
            high,
            within: [low, high],
            over: false,
            picture,
        });
        drawing
    }

    pub fn push(&mut self, item: Item) {
        self.items.push(item);
        self.layers.push(self.layer);
        self.parts.push(self.part);
    }

    pub fn append(&mut self, other: Self) {
        let after = self.dimensions.len();
        self.parts.resize(self.items.len(), None);
        self.items.extend(other.items);
        self.layers.extend(other.layers);
        self.parts
            .extend(other.parts.into_iter().map(|p| p.map(|p| p + after)));
        self.parts.resize(self.items.len(), None);
        self.dimensions.extend(other.dimensions);
    }

    /// The dimension that each item is part of, if any.
    pub fn parts(&self) -> impl Iterator<Item = Option<usize>> + '_ {
        let all = self.parts.iter().copied().chain(std::iter::repeat(None));
        all.take(self.items.len())
    }

    /// Starts a length of a dimension, which what is added from now on is part of.
    pub fn start_dimension(&mut self, dimension: PaperDimension) {
        self.part = Some(self.dimensions.len());
        self.dimensions.push(dimension);
    }

    /// The layer of each item, which is 0 where none was given.
    pub fn layers(&self) -> impl Iterator<Item = &'static str> {
        let named = |l: &&'static str| if l.is_empty() { "0" } else { *l };
        self.layers.iter().map(named)
    }

    pub fn line(&mut self, points: Vec<Point2>, width: f64, color: Color) {
        self.stroke(points, false, width, color, Dashes::SOLID);
    }

    pub fn dashed(&mut self, points: Vec<Point2>, width: f64, color: Color) {
        self.stroke(points, false, width, color, Dashes::DASHED);
    }

    pub fn outline(&mut self, points: Vec<Point2>, width: f64, color: Color) {
        self.stroke(points, true, width, color, Dashes::SOLID);
    }

    fn stroke(
        &mut self,
        points: Vec<Point2>,
        closed: bool,
        width: f64,
        color: Color,
        pattern: Dashes,
    ) {
        self.push(Item::Line {
            points,
            closed,
            width: self.pen.width.unwrap_or(width),
            color,
            pattern: self.pen.pattern.unwrap_or(pattern),
        });
    }

    pub fn fill(&mut self, loops: Vec<Vec<Point2>>, color: Color) {
        self.push(Item::Fill { loops, color });
    }

    /// Adds the lines of a pattern that has been worked out already.
    pub fn hatched(&mut self, lines: Vec<[Point2; 2]>, spacing: f64) {
        if !lines.is_empty() && spacing >= CLOSEST {
            self.push(Item::Hatch { lines, spacing });
        }
    }

    /// Adds the patterns on faces that a view looks at, placed by `paper`, which
    /// takes millimetres.
    fn ruled(&mut self, all: Vec<Ruled>, scale: f64, paper: impl Fn(f64, f64) -> Point2) {
        self.layer = "Patterns";
        for Ruled { lines, spacing } in all {
            let place = |q: glam::Vec2| paper(f64::from(q.x) * 1000.0, f64::from(q.y) * 1000.0);
            let lines = lines.into_iter().map(|l| l.map(place)).collect();
            self.hatched(lines, spacing * 1000.0 / scale);
        }
    }

    /// Fills loops with a pattern, unless they are too thin to show one.
    pub fn hatch(&mut self, loops: &[Vec<Point2>], hatch: Hatch, patterns: &Patterns, scale: f64) {
        let sizes = Sizes::paper(scale);
        let spacing = patterns.closest(hatch, sizes);
        // Real things can be too small to show at this scale.
        if spacing < CLOSEST {
            return;
        }
        let loops: Vec<_> = loops
            .iter()
            .filter(|l| has_room(l, 1.0))
            .map(|l| &l[..])
            .collect();
        let lines = patterns.lines(hatch, &loops, sizes);
        if !lines.is_empty() {
            self.push(Item::Hatch { lines, spacing });
        }
    }

    pub fn text(&mut self, at: Point2, height: f64, text: &str, color: Color, align: Align) {
        self.push(Item::Text {
            at,
            angle: 0.0,
            height,
            text: text.into(),
            color,
            align,
            look: Lettering::default(),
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
                Item::Picture { within, .. } => within.iter().copied().for_each(&mut take),
                Item::Line { points, .. } => points.iter().copied().for_each(&mut take),
                Item::Hatch { lines, .. } => lines.iter().flatten().copied().for_each(&mut take),
                Item::Fill { loops, .. } => loops.iter().flatten().copied().for_each(&mut take),
                Item::Text {
                    at,
                    height,
                    text,
                    align,
                    angle,
                    look,
                    ..
                } => {
                    let width = width_in(text, *height, *look);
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

    /// Only what is between two corners, the lowest first. Writing is kept whole
    /// if it starts inside.
    pub fn cropped(self, [low, high]: [Point2; 2]) -> Self {
        let mut kept = Self {
            dimensions: self.dimensions.clone(),
            ..Self::default()
        };
        let within = |q: &Point2| q.x >= low.x && q.x <= high.x && q.y >= low.y && q.y <= high.y;
        let parts: Vec<_> = self.parts().collect();
        for ((item, layer), part) in self.items.into_iter().zip(self.layers).zip(parts) {
            kept.layer = layer;
            kept.part = part;
            match item {
                // Plans have none.
                Item::Picture { .. } => kept.push(item),
                Item::Line {
                    mut points,
                    closed,
                    width,
                    color,
                    pattern,
                } => {
                    if points.iter().all(within) {
                        kept.push(Item::Line {
                            points,
                            closed,
                            width,
                            color,
                            pattern,
                        });
                        continue;
                    }
                    if closed && let Some(first) = points.first().copied() {
                        points.push(first);
                    }
                    for points in clip_path(&points, [low, high]) {
                        kept.push(Item::Line {
                            points,
                            closed: false,
                            width,
                            color,
                            pattern,
                        });
                    }
                }
                Item::Hatch { lines, spacing } => {
                    let parts = lines.iter().flat_map(|l| clip_path(l, [low, high]));
                    let lines: Vec<_> = parts.map(|l| [l[0], l[l.len() - 1]]).collect();
                    if !lines.is_empty() {
                        kept.push(Item::Hatch { lines, spacing });
                    }
                }
                Item::Fill { loops, color } => {
                    let loops = loops.into_iter().map(|l| clip_loop(l, [low, high]));
                    let loops: Vec<_> = loops.filter(|l| l.len() > 2).collect();
                    if !loops.is_empty() {
                        kept.push(Item::Fill { loops, color });
                    }
                }
                Item::Text { at, .. } => {
                    if within(&at) {
                        kept.push(item);
                    }
                }
            }
        }
        kept.layer = self.layer;
        kept
    }

    /// Only what is inside an outline, which can have corners that point inwards.
    /// Writing is kept whole if it starts there.
    pub fn within(self, shape: &Loop) -> Self {
        let mut kept = Self {
            dimensions: self.dimensions.clone(),
            ..Self::default()
        };
        let parts: Vec<_> = self.parts().collect();
        for ((item, layer), part) in self.items.into_iter().zip(self.layers).zip(parts) {
            kept.layer = layer;
            kept.part = part;
            match item {
                Item::Picture {
                    low,
                    high,
                    within,
                    over,
                    picture,
                } => kept.push(Item::Picture {
                    low,
                    high,
                    within,
                    over,
                    picture: Arc::new(picture.masked([low, high], shape)),
                }),
                Item::Line {
                    mut points,
                    closed,
                    width,
                    color,
                    pattern,
                } => {
                    if closed && let Some(first) = points.first().copied() {
                        points.push(first);
                    }
                    for points in path_within(&points, shape) {
                        kept.push(Item::Line {
                            points,
                            closed: false,
                            width,
                            color,
                            pattern,
                        });
                    }
                }
                Item::Hatch { lines, spacing } => {
                    let parts = lines.iter().flat_map(|l| path_within(l, shape));
                    let lines: Vec<_> = parts.map(|l| [l[0], l[l.len() - 1]]).collect();
                    if !lines.is_empty() {
                        kept.push(Item::Hatch { lines, spacing });
                    }
                }
                Item::Fill { loops, color } => {
                    for loops in paramaxis_core::within(&loops, shape) {
                        kept.push(Item::Fill { loops, color });
                    }
                }
                Item::Text { at, .. } => {
                    if is_inside(shape, at) {
                        kept.push(item);
                    }
                }
            }
        }
        kept.layer = self.layer;
        kept
    }

    /// Turns it all anticlockwise about its origin. What was level stays the right
    /// way up with the rest, and other writing still reads from below or the right.
    pub fn turn(&mut self, by: f64) {
        if by == 0.0 {
            return;
        }
        let (sin, cos) = by.sin_cos();
        let turned = |q: Point2| p(q.x * cos - q.y * sin, q.x * sin + q.y * cos);
        let turn = |q: &mut Point2| *q = turned(*q);
        self.dimensions.iter_mut().for_each(|d| d.each_point(turn));
        let mut pictures = vec![];
        for (i, item) in self.items.iter_mut().enumerate() {
            match item {
                Item::Picture { .. } => pictures.push(i),
                Item::Line { points, .. } => points.iter_mut().for_each(turn),
                Item::Hatch { lines, .. } => lines.iter_mut().flatten().for_each(turn),
                Item::Fill { loops, .. } => loops.iter_mut().flatten().for_each(turn),
                Item::Text {
                    at, angle, align, ..
                } => {
                    turn(at);
                    let was = *angle;
                    *angle = (*angle + by + PI).rem_euclid(2.0 * PI) - PI;
                    if was.abs() > 1e-6 && angle.abs() > FRAC_PI_2 + 1e-6 {
                        *angle -= PI.copysign(*angle);
                        *align = match align {
                            Align::Left => Align::Right,
                            Align::Centre => Align::Centre,
                            Align::Right => Align::Left,
                        };
                    }
                }
            }
        }
        // These are only shadows, which take up no room of their own.
        let rest = self
            .items
            .iter()
            .filter(|i| !matches!(i, Item::Picture { .. }));
        let rest = Self {
            items: rest.cloned().collect(),
            ..Self::default()
        };
        let around = rest.bounds();
        for i in pictures {
            if let Item::Picture {
                low,
                high,
                within,
                picture,
                ..
            } = &mut self.items[i]
            {
                let (shown, corners) = picture.turned([*low, *high], by);
                *picture = Arc::new(shown);
                [*low, *high] = corners;
                *within = around.map_or(corners, |(a, b)| [a, b]);
            }
        }
        // Nothing runs along the sheet any more, so it is lined up by its edges.
        self.marks = Default::default();
    }

    pub fn shift(&mut self, x: f64, y: f64) {
        for (marks, by) in self.marks.iter_mut().zip([x, y]) {
            marks.iter_mut().for_each(|m| *m += by);
        }
        let shifted = |q: &mut Point2| *q = p(q.x + x, q.y + y);
        self.dimensions
            .iter_mut()
            .for_each(|d| d.each_point(shifted));
        for item in &mut self.items {
            match item {
                Item::Picture {
                    low, high, within, ..
                } => [low, high].into_iter().chain(within).for_each(shifted),
                Item::Line { points, .. } => points.iter_mut().for_each(shifted),
                Item::Hatch { lines, .. } => lines.iter_mut().flatten().for_each(shifted),
                Item::Fill { loops, .. } => loops.iter_mut().flatten().for_each(shifted),
                Item::Text { at, .. } => shifted(at),
            }
        }
    }
}

/// The parts of a line through some points that are inside a box.
fn clip_path(points: &[Point2], [low, high]: [Point2; 2]) -> Vec<Vec<Point2>> {
    let mut parts: Vec<Vec<Point2>> = vec![];
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let (mut from, mut to) = (0.0_f64, 1.0_f64);
        // How far it is inside each side at its start, and how fast that falls.
        let sides = [
            (a.x - low.x, -dx),
            (high.x - a.x, dx),
            (a.y - low.y, -dy),
            (high.y - a.y, dy),
        ];
        for (inside, falls) in sides {
            if falls == 0.0 {
                if inside < 0.0 {
                    to = -1.0;
                }
            } else if falls > 0.0 {
                to = to.min(inside / falls);
            } else {
                from = from.max(inside / falls);
            }
        }
        if from >= to {
            continue;
        }
        let at = |t: f64| p(a.x + dx * t, a.y + dy * t);
        match parts.last_mut() {
            Some(part) if from == 0.0 && part.last() == Some(&a) => part.push(at(to)),
            _ => parts.push(vec![at(from), at(to)]),
        }
        // Exactly where the next begins, so that they join up.
        if to == 1.0
            && let Some(end) = parts.last_mut().and_then(|part| part.last_mut())
        {
            *end = b;
        }
    }
    parts
}

/// The parts of a line through some points that are inside an outline.
fn path_within(points: &[Point2], shape: &[Point2]) -> Vec<Vec<Point2>> {
    let mut parts: Vec<Vec<Point2>> = vec![];
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let next = shape.iter().cycle().skip(1);
        // Where it crosses each side.
        let crossed = shape.iter().zip(next).filter_map(|(c, d)| {
            let (ex, ey) = (d.x - c.x, d.y - c.y);
            let across = dx * ey - dy * ex;
            if across.abs() < 1e-12 {
                return None;
            }
            let t = ((c.x - a.x) * ey - (c.y - a.y) * ex) / across;
            let u = ((c.x - a.x) * dy - (c.y - a.y) * dx) / across;
            (t > 0.0 && t < 1.0 && (0.0..=1.0).contains(&u)).then_some(t)
        });
        let mut cuts: Vec<f64> = [0.0, 1.0].into_iter().chain(crossed).collect();
        cuts.sort_by(f64::total_cmp);
        let at = |t: f64| match t {
            0.0 => a,
            1.0 => b,
            t => p(a.x + dx * t, a.y + dy * t),
        };
        for cut in cuts.windows(2) {
            if cut[1] - cut[0] < 1e-9 || !is_inside(shape, at((cut[0] + cut[1]) / 2.0)) {
                continue;
            }
            let (from, to) = (at(cut[0]), at(cut[1]));
            match parts.last_mut() {
                Some(part) if part.last() == Some(&from) => part.push(to),
                _ => parts.push(vec![from, to]),
            }
        }
    }
    parts
}

/// A shape with everything outside a box taken off.
fn clip_loop(mut points: Vec<Point2>, [low, high]: [Point2; 2]) -> Vec<Point2> {
    let sides: [&dyn Fn(&Point2) -> f64; 4] = [
        &|q| q.x - low.x,
        &|q| high.x - q.x,
        &|q| q.y - low.y,
        &|q| high.y - q.y,
    ];
    for inside in sides {
        let next = points.iter().cycle().skip(1);
        let edges: Vec<_> = points.iter().copied().zip(next.copied()).collect();
        let cut = edges.into_iter().take(points.len()).flat_map(|(a, b)| {
            let (from, to) = (inside(&a), inside(&b));
            let crossing = (from * to < 0.0).then(|| {
                let t = from / (from - to);
                p(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
            });
            (from >= 0.0).then_some(a).into_iter().chain(crossing)
        });
        points = cut.collect();
    }
    points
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
    width_in(text, height, Lettering::default())
}

/// The same for text that may be bold.
pub fn width_in(text: &str, height: f64, look: Lettering) -> f64 {
    let width = match look.bold {
        true => crate::pdf::bold_width,
        false => crate::pdf::width,
    };
    let units: u32 = text.chars().map(|c| u32::from(width(c))).sum();
    f64::from(units) / 1000.0 * height / crate::pdf::CAPITALS
}

/// Draws whatever a viewport looks at, on paper but not yet in place on it.
pub fn of(
    doc: &Document,
    model: &BuildingModel,
    scene: &Arc<Scene>,
    sheet: &Sheet,
    viewport: &Viewport,
) -> Drawing {
    let scale = f64::from(viewport.scale);
    let side = match viewport.view {
        Placed::Elevation(facing) => Some(Some(Side::Facing(facing))),
        Placed::Section(id) => Some(Some(Side::Section(id))),
        Placed::Model => Some(None),
        Placed::Saved(id) => Some(Some(Side::Model(id))),
        _ => None,
    };
    let upright = side.map(|s| doc.upright(s)).unwrap_or_default();
    let shown = crate::viewing::all_shown(doc, model, scene, &upright);
    let (model, scene) = shown.as_ref().map_or((model, scene), |(m, s)| (m, s));
    let cut = upright.cut_to().map(|within| Arc::new(scene.cut(&within)));
    let scene = cut.as_ref().unwrap_or(scene);
    match viewport.view {
        Placed::Plan(view) => {
            // As it is in the phase that the plan shows.
            let moment = doc.moment_of(view);
            let own = moment.clone().map(|_| BuildingModel::at(doc, moment));
            let model = own.as_ref().unwrap_or(model);
            let Some(plan) = Plan::new(doc, model, view) else {
                return Drawing::default();
            };
            let mut drawing = plan.drawing();
            let whole = own.is_none().then_some(&**scene);
            if let Some(cast) = Cast::new(doc, &doc.sun(), model, whole, &plan) {
                shade(&mut drawing, &cast, &plan);
            }
            drawing.marks = marks(doc, view);
            if doc.view_settings(view).is_ok_and(|s| s.to_north) {
                drawing.turn(doc.survey().turn.to_radians());
            }
            drawing
        }
        Placed::Elevation(_) | Placed::Section(_) => {
            let source = match viewport.view {
                Placed::Section(id) => Source::Section(id),
                Placed::Elevation(facing) => Source::Facing(facing),
                _ => unreachable!("only those two are here"),
            };
            let mut drawing = elevation(doc, model, scene, scale, source);
            let blank = matches!(viewport.view, Placed::Section(id) if doc.is_drafting_view(id));
            let levels = doc.levels().into_iter().filter(|_| !blank);
            let levels = levels.filter_map(|id| doc.elevation(id).ok());
            drawing.marks[1] = levels.map(|z| z / scale).collect();
            drawing
        }
        Placed::Schedule(id) => {
            let listed = doc.model_listed(id, model);
            let rows = doc.schedule_rows(id, &listed).unwrap_or_default();
            let rows = match doc.schedule(id) {
                Ok(schedule) if schedule.by_sheet => {
                    let ids = rows.into_iter().flat_map(|row| match row {
                        ScheduleRow::Elements(ids) => ids,
                        _ => vec![],
                    });
                    let ids = ids.collect();
                    let seen = crate::referring::seen_on(doc, model, scene, sheet, &ids);
                    let rows = doc.schedule_rows_of(id, &listed, Some(&seen));
                    rows.unwrap_or_default()
                }
                _ => rows,
            };
            table(doc, &listed, id, &rows, viewport.part)
        }
        Placed::Model | Placed::Saved(_) => model_view(doc, scene, scale, &upright),
        Placed::Keynotes => keynotes(doc, sheet),
    }
}

/// Where the upright and level grids of a plan are on paper, and the edges that
/// it is cropped to.
fn marks(doc: &Document, view: ElementId) -> [Vec<f64>; 2] {
    let scale = f64::from(doc.view_scale(view).unwrap_or(100));
    let mut marks = [vec![], vec![]];
    for (_, line) in doc.straight_grids() {
        let (a, b) = (line.start, line.end);
        if (a.x - b.x).abs() < 0.01 {
            marks[0].push(a.x / scale);
        } else if (a.y - b.y).abs() < 0.01 {
            marks[1].push(a.y / scale);
        }
    }
    if let Some(corners) = doc.crop(view) {
        marks[0].extend(corners.map(|q| q.x / scale));
        marks[1].extend(corners.map(|q| q.y / scale));
    }
    marks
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
        // Nothing can be measured off a view at an angle.
        Placed::Schedule(id) | Placed::Saved(id) => (name(id), None),
        Placed::Model => {
            let title = match doc.upright(None).saved {
                Some(_) => "3D View",
                None => "Isometric",
            };
            (title.into(), None)
        }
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
    scene: &Arc<Scene>,
    scale: f64,
    source: Source,
) -> Drawing {
    let side = match source {
        Source::Facing(facing) => Side::Facing(facing),
        Source::Section(id) => Side::Section(id),
    };
    let upright = doc.upright(Some(side));
    let mut drawing = Drawing::default();
    let pens = doc.pens(scale as u32);
    let look = doc.upright_look(&upright, model).ok();
    let write = |drawing: &mut Drawing| {
        for (id, written) in doc.written_on(side, scale, model) {
            let category = written.category();
            drawing.layer = category.name();
            let paint = look.as_ref().and_then(|l| l.of(id)).unwrap_or_default();
            drawing.pen = Pen::of(&paint, &pens, category.kind(), false);
            let ink = crate::plan::ink_of(paint).unwrap_or(INK);
            crate::plan::Mark::new(doc, written).add_to(drawing, scale, ink);
        }
        drawing.pen = Pen::default();
    };
    let blank = matches!(side, Side::Section(id) if doc.is_drafting_view(id));
    let shape = upright.cropped_shape();
    let shape = shape.map(|s| {
        s.iter()
            .map(|q| p(q.x / scale, q.y / scale))
            .collect::<Loop>()
    });
    if blank {
        write(&mut drawing);
        return match upright.cropped_to() {
            Some(CropFrame { low, high, .. }) => {
                let corner = |[x, y]: [f64; 2]| p(x / scale, y / scale);
                let drawing = drawing.cropped([corner(low), corner(high)]);
                match &shape {
                    Some(shape) => drawing.within(shape),
                    None => drawing,
                }
            }
            None => drawing,
        };
    }
    let mut steps = vec![];
    // A callout shows what the view it is of does.
    let source = match doc.whole_side(side) {
        Side::Facing(facing) => Source::Facing(facing),
        Side::Section(id) => Source::Section(id),
        _ => source,
    };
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
            steps = doc.section_steps(id).unwrap_or_default();
            let nearest = steps.iter().map(|s| s.beyond).fold(f64::MAX, f64::min);
            let range = (nearest, depth - nearest);
            (Plane::section(line), range, Some(line.length()))
        }
    };
    let Some([(left, right), (bottom, top)]) = extent(model, &plane) else {
        return drawing;
    };
    let (left, right) = match crop {
        Some(length) => (0.0, length),
        None => (left, right),
    };
    let frame = upright.cropped_to();
    let (left, right, bottom, top) = match frame {
        Some(CropFrame { low, high, .. }) => {
            let (from, to) = match crop {
                Some(_) => (low[0].max(left), high[0].min(right)),
                None => (low[0], high[0]),
            };
            (from, to.max(from), low[1], high[1])
        }
        None => (left, right, bottom, top),
    };
    let paper = |x: f64, z: f64| p(x / scale, z / scale);

    let (fx, fy) = plane.forward();
    let sight = Sight::along(upright.detail_level(), (fx, fy));
    let style = upright.visual_style();
    let forward = Vec3::new(fx as f32, fy as f32, 0.0);
    let depth = (range.1 / 1000.0) as f32;
    let middle = plane.point((left + right) / 2.0, range.0);
    let mut parts = paramaxis_view::NO_STEPS;
    if steps.len() > 1 {
        let centre = (left + right) / 2.0;
        for (to, step) in parts.iter_mut().zip(&steps) {
            let measures = [step.from - centre, step.to - centre, step.beyond - range.0];
            *to = measures.map(|v| (v / 1000.0) as f32);
        }
    }
    let size = (right - left, top - bottom);
    let picture = picture(
        &Shot {
            view: Projection::Flat(FlatView {
                centre: scene.locate(middle, (bottom + top) / 2.0),
                forward,
                half_height: (size.1 / 2000.0) as f32,
                depth,
                steps: parts,
            }),
            scene: scene.clone(),
            style,
            sight,
            sun: crate::sun::light_of(doc, &doc.sun(), &upright, None),
            only_shadows: None,
            dark: false,
            lines: Lines::on_paper(Arc::new(pens.clone()), 1.0),
            size: (0, 0),
        },
        (size.0 / scale, size.1 / scale),
    );
    let has_picture = picture.is_some();
    if let Some(picture) = picture {
        drawing.layer = "Pictures";
        drawing.push(Item::Picture {
            low: paper(left, bottom),
            high: paper(right, top),
            within: [paper(left, bottom), paper(right, top)],
            over: false,
            picture,
        });
    }
    let viewpoint = Viewpoint {
        origin: scene.locate(plane.point(0.0, range.0), 0.0),
        forward,
        up: Vec3::Z,
        depth,
        sight,
        see_through: style == VisualStyle::Wireframe,
        crop: (crop.is_some() || frame.is_some())
            .then_some(((left / 1000.0) as f32, (right / 1000.0) as f32)),
    };
    // Realistic pictures go without.
    let mut ruled = vec![];
    let lines = match style == VisualStyle::Realistic && has_picture {
        true => vec![],
        false if steps.len() > 1 => {
            let parts = steps.iter().filter_map(|step| {
                let (from, to) = (step.from.max(left), step.to.min(right));
                let view = Viewpoint {
                    origin: scene.locate(plane.point(0.0, step.beyond), 0.0),
                    depth: ((range.0 + range.1 - step.beyond) / 1000.0) as f32,
                    crop: Some(((from / 1000.0) as f32, (to / 1000.0) as f32)),
                    ..viewpoint
                };
                (to > from).then(|| {
                    ruled.extend(scene.hatching(&view, scale, CLOSEST * scale / 1000.0));
                    scene.owned_outline(&view)
                })
            });
            parts.flatten().collect()
        }
        false => {
            ruled = scene.hatching(&viewpoint, scale, CLOSEST * scale / 1000.0);
            scene.owned_outline(&viewpoint)
        }
    };
    drawing.ruled(ruled, scale, paper);
    for ([a, b], paint, keeps, id) in lines {
        // On the layer of what it is an edge of, for CAD files.
        let category = id.and_then(|id| doc.category(id).ok());
        drawing.layer = category.map_or("Outlines", |c| c.name());
        let ends = [a, b].map(|q| paper(f64::from(q.x) * 1000.0, f64::from(q.y) * 1000.0));
        drawing.pen = Pen::of(&paint, &pens, CategoryKind::Model, false);
        drawing.line(ends.to_vec(), THIN, edge_ink(paint, style, keeps));
        drawing.pen = Pen::default();
    }
    if crop.is_some() {
        let faces = stepped_faces(model, &plane, &steps, sight);
        let view = EdgeView::Upright(Some(side));
        let linework = Linework::new(doc, model, view, scale as u32);
        let paints = doc.painted(&upright, model).paints;
        let shown = faces.iter().filter_map(|f| {
            let clip = |(x, z): &(f64, f64)| paper(x.clamp(left, right), *z);
            let outline: Vec<_> = f.outline.iter().map(clip).collect();
            let wide = outline.iter().any(|q| (q.x - outline[0].x).abs() > 1e-6);
            let paint = paints.get(&f.id).copied().unwrap_or_default();
            let corners = f.outline.iter().chain(f.outline.first()).map(|(x, z)| {
                let at = plane.point(*x, f.beyond);
                [at.x, at.y, *z]
            });
            // Only where some of it is drawn in a way of its own.
            let runs = linework.is_on(f.id).then(|| {
                let runs = linework.runs_of(f.id, &corners.collect::<Vec<_>>());
                let runs = runs.into_iter().map(|(own, run)| {
                    let run = run
                        .iter()
                        .map(|[x, y, z]| clip(&(plane.across(p(*x, *y)), *z)));
                    (own, run.collect::<Vec<_>>())
                });
                runs.collect::<Vec<_>>()
            });
            wide.then_some((outline, paint, runs))
        });
        let shown: Vec<_> = shown.collect();
        drawing.layer = "Cut";
        // Outlines go under the fills, so what is joined reads as one.
        for (outline, paint, runs) in &shown {
            drawing.pen = Pen::of(paint, &pens, CategoryKind::Model, true).covered();
            let ink = crate::plan::ink_of(*paint).unwrap_or(INK);
            let Some(runs) = runs else {
                drawing.outline(outline.clone(), THICK, ink);
                continue;
            };
            for (_, run) in runs.iter().filter(|(own, _)| own.is_none()) {
                drawing.line(run.clone(), THICK, ink);
            }
        }
        drawing.pen = Pen::default();
        for (outline, ..) in &shown {
            drawing.fill(vec![outline.clone()], CUT_FILL);
        }
        for (own, run) in shown.into_iter().filter_map(|(.., runs)| runs).flatten() {
            if let Some(own) = own {
                drawing.pen = own.pen;
                drawing.line(run, THIN, own.color());
            }
        }
        drawing.pen = Pen::default();
        if upright.detail_level() >= paramaxis_core::DetailLevel::Medium {
            let patterns = doc.patterns();
            let layers = stepped_layers(model, &plane, &steps);
            let within = |(x, z): (f64, f64)| paper(x.clamp(left, right), z);
            for (face, coat) in &layers.faces {
                if let Some(coat) = coat.filter(|_| style.is_colored()) {
                    let outline = face.outline.iter().map(|q| within(*q)).collect();
                    drawing.fill(vec![outline], crate::plan::cut_color(coat, false));
                }
                if let Some(coat) = coat {
                    let outline = face.outline.iter().map(|q| within(*q)).collect();
                    drawing.hatch(&[outline], coat.hatch, &patterns, scale);
                }
            }
            for (_, [a, b]) in layers.joints {
                let is_out = |x: f64| x < left || x > right;
                if !(is_out(a.0) && is_out(b.0)) {
                    drawing.line(vec![within(a), within(b)], THIN, INK);
                }
            }
        }
    }

    // The part that each callout shows, but for the one that this is.
    let callouts = |drawing: &mut Drawing| {
        for callout in crate::callouts::on_side(doc, side) {
            callout.add_to(drawing, |q| paper(q.x, q.y));
        }
    };
    // Levels and grids run on past the frame, but nothing else does.
    if let Some(CropFrame { low, high, .. }) = frame {
        write(&mut drawing);
        callouts(&mut drawing);
        drawing = drawing.cropped([paper(low[0], low[1]), paper(high[0], high[1])]);
        if let Some(shape) = &shape {
            drawing = drawing.within(shape);
        }
    }

    let margin = 12.0;
    let (from, to) = (left / scale - margin, right / scale + margin);
    drawing.layer = Category::Levels.name();
    for level in doc.levels() {
        let height = doc.elevation(level).unwrap_or_default();
        if frame.is_some() && !(bottom..=top).contains(&height) {
            continue;
        }
        let y = height / scale;
        drawing.dashed(vec![p(from, y), p(to, y)], THIN, FAINT);
        let name = doc.name(level).unwrap_or_default();
        let shown = crate::properties::number(height, "");
        let (bubbles, elbows) = (doc.level_bubbles(level), doc.level_elbows(level));
        let (bubbles, elbows) = (bubbles.unwrap_or_default(), elbows.unwrap_or_default());
        for side in (0..2).filter(|side| bubbles[*side]) {
            let (end, way, align) = [(from, -1.0, Align::Right), (to, 1.0, Align::Left)][side];
            let mut at = (end, y);
            if let Some(elbow) = GridName::new(elbows[side]).elbow {
                let corners = elbow.map(|[out, up]| (end + out * way, y + up));
                drawing.line(corners.map(|(x, y)| p(x, y)).to_vec(), THIN, FAINT);
                at = corners[3];
            }
            let x = at.0 + 1.5 * way;
            drawing.text(p(x, at.1 + 1.8), TEXT, name, INK, align);
            drawing.text(p(x, at.1 - 1.8), TEXT * 0.8, &shown, INK, align);
        }
    }
    drawing.layer = Category::Grids.name();
    for (id, line) in doc.straight_grids() {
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
    if frame.is_none() {
        write(&mut drawing);
        callouts(&mut drawing);
    }
    drawing
}

/// Every keynote in use on a sheet, with what it stands for.
fn keynotes(doc: &Document, sheet: &Sheet) -> Drawing {
    let mut drawing = Drawing::on(Category::Tags.name());
    let views: Vec<_> = sheet.viewports.iter().map(|v| v.view).collect();
    let mut used = doc.keynotes_on(&views);
    if doc.keynote_table().is_some_and(|t| t.by_sheet) {
        let numbers = used.iter_mut().zip(1..);
        numbers.for_each(|((key, _), i)| *key = i.to_string());
    }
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

/// What an edge is drawn in. Where faces have the colour, edges are as usual
/// unless they keep their own.
fn edge_ink(paint: Graphics, style: VisualStyle, keeps_color: bool) -> Color {
    let paint = Graphics {
        color: paint.color.filter(|_| keeps_color || !style.is_colored()),
        ..paint
    };
    crate::plan::ink_of(paint).unwrap_or(INK)
}

/// Dots for each millimetre, which is 200 to the inch, and the most in all.
const DOTS: f64 = 200.0 / 25.4;
const MOST_DOTS: f64 = 8.0e6;

/// What is more than lines in a view, as so many millimetres on paper. `None`
/// if it is only lines, or there is nothing to draw it with.
fn picture(shot: &Shot, (width, height): (f64, f64)) -> Option<Arc<Picture>> {
    let is_lines = match shot.style {
        VisualStyle::Wireframe => true,
        style => !style.is_colored() && shot.sun.is_none(),
    };
    let is_lines = is_lines && shot.only_shadows.is_none();
    if is_lines && !shot.scene.has_clouds() || !(width * height).is_finite() {
        return None;
    }
    let dots = DOTS.min((MOST_DOTS / (width * height).max(1e-6)).sqrt());
    let dots = dots.min(8000.0 / width.max(height).max(1e-6));
    let size = [width, height].map(|v| (v * dots).round().max(1.0) as u32);
    let size = (size[0], size[1]);
    let shot = Shot {
        size,
        lines: Lines {
            pixels: dots as f32,
            ..shot.lines.clone()
        },
        ..shot.clone()
    };
    let take = |shot: &Shot| {
        let pixels = shot.take()?;
        Some(iced::widget::image::Handle::from_rgba(
            size.0, size.1, pixels,
        ))
    };
    let handle = take(&shot)?;
    let is_white = !shot.style.is_colored();
    let dark = is_white.then(|| take(&Shot { dark: true, ..shot }));
    let dark = dark.flatten();
    Some(Arc::new(Picture { size, handle, dark }))
}

/// A 3D view just as it is on screen, but in light colours. `None` if there is
/// no graphics processor.
pub fn screen(shot: &Shot) -> Option<Arc<Picture>> {
    let pixels = shot.take()?;
    let (w, h) = shot.size;
    let handle = iced::widget::image::Handle::from_rgba(w, h, pixels);
    Some(Arc::new(Picture {
        size: shot.size,
        handle,
        dark: None,
    }))
}

/// Puts a plan's shadows over it.
fn shade(drawing: &mut Drawing, cast: &Cast, plan: &Plan) {
    let (shot, corners) = cast.shot(plan.detail.into());
    let scale = f64::from(plan.scale);
    let [low, high] = corners.map(|q| p(q.x / scale, q.y / scale));
    let Some(picture) = picture(&shot, (high.x - low.x, high.y - low.y)) else {
        return;
    };
    // It takes up no more of the sheet for having shadows.
    let (a, b) = drawing.bounds().unwrap_or((low, high));
    drawing.layer = "Pictures";
    drawing.push(Item::Picture {
        low,
        high,
        within: [a, b],
        over: true,
        picture,
    });
}

/// The whole model, from where the view was saved or else from the south east
/// and above. Nothing is smaller for being further off.
fn model_view(doc: &Document, scene: &Arc<Scene>, scale: f64, upright: &Upright) -> Drawing {
    let mut drawing = Drawing::on("Outlines");
    let pens = doc.pens(scale as u32);
    let (style, sight) = (upright.visual_style(), Sight::from(upright.detail_level()));
    let sun = crate::sun::light_of(doc, &doc.sun(), upright, Some(scene));
    let forward = match &upright.saved {
        Some(saved) => -Camera::from_parts(Vec3::ZERO, 1.0, saved.turned()).eye(),
        None => Vec3::new(-1.0, 1.0, -1.0),
    }
    .normalize();
    let reach = scene.radius() * 2.0 + 1.0;
    let viewpoint = Viewpoint {
        origin: scene.centre() - forward * reach,
        forward,
        up: forward.cross(Vec3::Z).cross(forward).normalize(),
        depth: reach * 3.0,
        sight,
        see_through: style == VisualStyle::Wireframe,
        crop: None,
    };
    let paper = |x: f32, y: f32| {
        let on_paper = |v: f32| f64::from(v) * 1000.0 / scale;
        p(on_paper(x), on_paper(y))
    };
    // All that there is, with room for the shadows beside it.
    let around = match sun.as_ref().and_then(|s| s.ground) {
        Some(_) => scene.radius() * 1.6,
        None => scene.radius(),
    }
    .max(0.1);
    let side = f64::from(around) * 2000.0 / scale;
    let picture = picture(
        &Shot {
            scene: scene.clone(),
            view: Projection::Flat(FlatView {
                steps: paramaxis_view::NO_STEPS,
                centre: viewpoint.origin,
                forward,
                half_height: around,
                depth: viewpoint.depth,
            }),
            style,
            sight,
            sun,
            only_shadows: None,
            dark: false,
            lines: Lines::on_paper(Arc::new(pens.clone()), 1.0),
            size: (0, 0),
        },
        (side, side),
    );
    let mut lines = scene.painted_outline(&viewpoint);
    let ends = || lines.iter().flat_map(|(ends, ..)| ends);
    let mut low = ends().fold(glam::Vec2::INFINITY, |a, q| a.min(*q));
    let mut high = ends().fold(glam::Vec2::NEG_INFINITY, |a, q| a.max(*q));
    if lines.is_empty() {
        // A scan has no edges.
        (low, high) = (glam::Vec2::splat(-around), glam::Vec2::splat(around));
    }
    // The frame is as large here as it is where the view looks.
    let frame = upright.cropped_to().zip(upright.saved).map(|(crop, from)| {
        let [x, y, z] = from.target;
        let target = scene.locate(Point2::new(x, y), z) - viewpoint.origin;
        let right = viewpoint.forward.cross(viewpoint.up);
        let middle = glam::Vec2::new(target.dot(right), target.dot(viewpoint.up));
        let far = from.distance / 1000.0;
        let edge = |at: [f64; 2]| middle + glam::DVec2::from_array(at).as_vec2() * far as f32;
        [edge(crop.low), edge(crop.high)]
    });
    if let Some([from, to]) = frame {
        low = low.max(from);
        high = high.min(to).max(low);
    }
    if picture.is_some() && style == VisualStyle::Realistic {
        lines.clear();
    }
    let ruled = match style == VisualStyle::Realistic && picture.is_some() {
        true => vec![],
        false => scene.hatching(&viewpoint, scale, CLOSEST * scale / 1000.0),
    };
    if let Some(picture) = picture {
        drawing.layer = "Pictures";
        drawing.push(Item::Picture {
            low: paper(-around, -around),
            high: paper(around, around),
            within: [paper(low.x, low.y), paper(high.x, high.y)],
            over: false,
            picture,
        });
    }
    drawing.ruled(ruled, scale, |x, y| p(x / scale, y / scale));
    drawing.layer = "Outlines";
    for (line, paint, keeps) in lines {
        let ends = line.map(|q| paper(q.x, q.y));
        drawing.pen = Pen::of(&paint, &pens, CategoryKind::Model, false);
        drawing.line(ends.to_vec(), THIN, edge_ink(paint, style, keeps));
        drawing.pen = Pen::default();
    }
    match frame {
        Some(corners) => drawing.cropped(corners.map(|q| paper(q.x, q.y))),
        None => drawing,
    }
}

/// A schedule as a table, with each column as wide as it needs to be. One of
/// several parts has the same columns and headings as the others.
fn table(
    doc: &Document,
    model: &BuildingModel,
    id: ElementId,
    rows: &[ScheduleRow],
    part: Option<SchedulePart>,
) -> Drawing {
    const GAP: f64 = 2.0;
    const STRIPE: u8 = 238;
    let mut drawing = Drawing::on("Schedules");
    let Ok(schedule) = doc.schedule(id) else {
        return drawing;
    };
    let columns = schedule::columns(doc, schedule);
    let worked = doc.schedule_worked(schedule, rows, model);
    let look = schedule.look;
    // Of the headings, then of the rest.
    let sizes = [look.headings, look.text].map(|s| s.unwrap_or(TEXT));
    let looks = [look.headings_look, look.text_look];
    let least = [look.heading_row.or(look.row), look.row];
    // How high a row of some lines is, in letters of some size, and how far
    // it is from one of those lines to the next.
    let between = |size: f64| size * 1.6;
    let high = |lines: usize, part: usize| {
        let size = sizes[part];
        let text = (lines.max(1) - 1) as f64 * between(size) + size * 1.4;
        least[part].map_or(text + size, |row| row.max(text))
    };
    let blank = || vec![String::new(); columns.len()];
    let mut cells: Vec<Vec<String>> = vec![];
    if !look.no_headings {
        cells.push(columns.iter().map(|c| c.heading.clone()).collect());
    }
    let headings = cells.len();
    if look.gap {
        cells.push(blank());
    }
    let mut colors = vec![vec![None; columns.len()]; cells.len()];
    let first = cells.len();
    for row in rows {
        colors.push(schedule::highlights(doc, model, schedule, &worked, row));
        cells.push(match row {
            ScheduleRow::Header(title) => vec![title.clone()],
            ScheduleRow::Blank => blank(),
            _ => schedule::cells(doc, model, schedule, &worked, row),
        });
    }
    let is_whole = |row: &[String]| row.len() != columns.len() || columns.is_empty();
    let mut widths: Vec<f64> = columns
        .iter()
        .enumerate()
        .map(|(i, column)| {
            let shown = cells.iter().enumerate();
            let shown = shown.filter(|(_, row)| !is_whole(row));
            let widest = shown.map(|(n, row)| {
                let part = usize::from(n >= headings);
                width_in(&row[i], sizes[part], looks[part])
            });
            let needed = || widest.fold(10.0, f64::max) + GAP * 2.0;
            column.width.unwrap_or_else(needed)
        })
        .collect();
    let over = match look.no_headings {
        true => vec![],
        false => schedule.headings_over(),
    };
    // Room for those that go across several, where the columns can give it.
    let mut at = 0;
    for (name, count) in &over {
        let across = at..at + count;
        at += count;
        let free = across.clone().filter(|i| columns[*i].width.is_none());
        let free: Vec<_> = free.collect();
        let has: f64 = widths[across].iter().sum();
        let needs = name.map_or(0.0, |n| width_in(n, sizes[0], looks[0]) + GAP * 2.0);
        for i in &free {
            widths[*i] += (needs - has).max(0.0) / free.len() as f64;
        }
    }
    if let Some(part) = part {
        let kept = part.rows(rows);
        let is_kept = |n: usize| n < first || kept.contains(&(n - first));
        let mut n = 0..;
        cells.retain(|_| n.next().is_some_and(is_kept));
        let mut n = 0..;
        colors.retain(|_| n.next().is_some_and(is_kept));
    }
    let total: f64 = widths.iter().sum();
    let mut y = 0.0;
    if !look.no_title {
        let size = look.title.unwrap_or(TEXT * 1.3);
        let at = p(0.0, size * 1.5);
        let title = match part {
            Some(part) => format!("{} ({} of {})", schedule.name, part.nth, part.of),
            None => schedule.name.clone(),
        };
        words(&mut drawing, at, size, &title, Align::Left, look.title_look);
    }
    if !over.is_empty() {
        let mut x = 0.0;
        let mut at = 0;
        let spans: Vec<_> = over
            .iter()
            .map(|(name, count)| {
                let width: f64 = widths[at..at + count].iter().sum();
                at += count;
                let room = width - GAP * 2.0;
                let lines = wrapped(name.unwrap_or_default(), room, sizes[0], looks[0]);
                (name.is_some(), width, lines)
            })
            .collect();
        let most = spans.iter().map(|(_, _, l)| l.len()).max().unwrap_or(1);
        let height = high(most, 0);
        let top = (height - (most - 1) as f64 * between(sizes[0])) / 2.0;
        for (is_named, width, lines) in spans {
            if x > 0.0 && !look.no_lines {
                drawing.line(vec![p(x, 0.0), p(x, -height)], THIN, INK);
            }
            for (k, line) in lines.iter().enumerate().filter(|(_, l)| !l.is_empty()) {
                let down = top + k as f64 * between(sizes[0]);
                let middle = p(x + width / 2.0, -down);
                words(
                    &mut drawing,
                    middle,
                    sizes[0],
                    line,
                    Align::Centre,
                    looks[0],
                );
            }
            // The headings of other columns go all the way up.
            if is_named {
                drawing.line(vec![p(x, -height), p(x + width, -height)], THIN, INK);
            }
            x += width;
        }
        y -= height;
    }
    // Where it is ruled from top to bottom: not through rows of one cell.
    let mut ruled: Vec<[f64; 2]> = vec![];
    for (n, row) in cells.iter().enumerate() {
        let mut x = 0.0;
        // A heading has one cell, however many columns there are.
        let whole = is_whole(row);
        let part = usize::from(n >= headings);
        let (size, lettering) = (sizes[part], looks[part]);
        let lines: Vec<Vec<String>> = row
            .iter()
            .enumerate()
            .map(|(i, shown)| match !whole && columns[i].width.is_some() {
                true => wrapped(shown, widths[i] - GAP * 2.0, size, lettering),
                false => vec![shown.clone()],
            })
            .collect();
        let most = lines.iter().map(Vec::len).max().unwrap_or(1);
        let height = high(most, part);
        // Lines of a cell that has fewer than others start level with theirs.
        let top = (height - (most - 1) as f64 * between(size)) / 2.0;
        if look.stripes && n >= first && (n - first) % 2 == 1 {
            let corners = [(0.0, y - height), (total, y - height), (total, y), (0.0, y)];
            let grey = Color::from_rgb8(STRIPE, STRIPE, STRIPE);
            let tint = look.tint.map_or(grey, |c| Color::from_rgb8(c.r, c.g, c.b));
            drawing.fill(vec![corners.map(|(x, y)| p(x, y)).to_vec()], tint);
        }
        for (i, lines) in lines.iter().enumerate() {
            let width = if whole { total } else { widths[i] };
            let color = colors[n].get(i).copied().flatten();
            if let Some(c) = color.filter(|_| !whole) {
                let cell = vec![
                    p(x, y - height),
                    p(x + width, y - height),
                    p(x + width, y),
                    p(x, y),
                ];
                drawing.fill(vec![cell], Color::from_rgb8(c.r, c.g, c.b));
            }
            let side = match whole {
                true => CellAlign::Left,
                false => columns[i].align,
            };
            let (at, align) = match side {
                CellAlign::Left => (x + GAP, Align::Left),
                CellAlign::Centre => (x + width / 2.0, Align::Centre),
                CellAlign::Right => (x + width - GAP, Align::Right),
            };
            for (k, line) in lines.iter().enumerate().filter(|(_, l)| !l.is_empty()) {
                let down = top + k as f64 * between(size);
                words(&mut drawing, p(at, y - down), size, line, align, lettering);
            }
            x += width;
        }
        match ruled.last_mut() {
            _ if whole => {}
            Some(last) if last[1] == y => last[1] = y - height,
            _ => ruled.push([y, y - height]),
        }
        let pen = if n + 1 == headings { MEDIUM } else { THIN };
        y -= height;
        // There is always one under the headings.
        if !look.no_lines || n + 1 == headings {
            drawing.line(vec![p(0.0, y), p(total, y)], pen, INK);
        }
    }
    drawing.outline(
        vec![p(0.0, 0.0), p(total, 0.0), p(total, y), p(0.0, y)],
        MEDIUM,
        INK,
    );
    let mut x = 0.0;
    let between = widths.len().saturating_sub(1);
    let between = if look.no_lines { 0 } else { between };
    for width in &widths[..between] {
        x += width;
        for [from, to] in &ruled {
            drawing.line(vec![p(x, *from), p(x, *to)], THIN, INK);
        }
    }
    drawing
}

/// Some words in a table, underlined if they are to be.
fn words(drawing: &mut Drawing, at: Point2, size: f64, text: &str, align: Align, look: Lettering) {
    drawing.push(Item::Text {
        at,
        angle: 0.0,
        height: size,
        text: text.into(),
        color: INK,
        align,
        look,
    });
    if look.underline && !text.trim().is_empty() {
        let width = width_in(text, size, look);
        let left = match align {
            Align::Left => at.x,
            Align::Centre => at.x - width / 2.0,
            Align::Right => at.x - width,
        };
        let y = at.y - size * 0.75;
        let pen = size * crate::notes::UNDERLINE;
        drawing.line(vec![p(left, y), p(left + width, y)], pen, INK);
    }
}

/// Text as lines no wider than that, broken between words where they can be.
fn wrapped(text: &str, width: f64, height: f64, look: Lettering) -> Vec<String> {
    let fits = |text: &str| width_in(text, height, look) <= width + 1e-6;
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let last = lines.last_mut().expect("there is always one");
        let both = match last.is_empty() {
            true => word.to_string(),
            false => format!("{last} {word}"),
        };
        if fits(&both) {
            *last = both;
            continue;
        }
        if !last.is_empty() {
            lines.push(String::new());
        }
        // A word that is too long by itself goes on wherever it is full.
        for letter in word.chars() {
            let last = lines.last_mut().expect("there is always one");
            if !last.is_empty() && !fits(&format!("{last}{letter}")) {
                lines.push(letter.into());
            } else {
                last.push(letter);
            }
        }
    }
    lines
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_go_on_the_next_line_where_there_is_no_room() {
        let all = "Single flush door, painted";
        assert_eq!(wrapped(all, 500.0, TEXT, Lettering::default()), [all]);
        let lines = wrapped(all, 20.0, TEXT, Lettering::default());
        assert!(lines.len() > 1 && lines.join(" ") == all, "{lines:?}");
        let long = wrapped("Incombustible", 8.0, TEXT, Lettering::default());
        assert!(long.len() > 1 && long.concat() == "Incombustible");
        for line in lines.iter().chain(&long) {
            assert!(width_of(line, TEXT) <= 20.0, "{line}");
        }
        assert_eq!(wrapped("", 8.0, TEXT, Lettering::default()), [""]);
        // Never without end, however narrow.
        assert_eq!(wrapped("ab", 0.1, TEXT, Lettering::default()), ["a", "b"]);
    }

    const BOX: [Point2; 2] = [p0(0.0, 0.0), p0(10.0, 10.0)];

    const fn p0(x: f64, y: f64) -> Point2 {
        Point2 { x, y }
    }

    #[test]
    fn lines_are_cut_at_the_edge() {
        // In, out, and back in.
        let path = [p(5.0, 5.0), p(15.0, 5.0), p(15.0, 8.0), p(5.0, 8.0)];
        let parts = clip_path(&path, BOX);
        assert_eq!(
            parts,
            [
                vec![p(5.0, 5.0), p(10.0, 5.0)],
                vec![p(10.0, 8.0), p(5.0, 8.0)]
            ]
        );
        let inside = [p(1.0, 1.0), p(2.0, 3.0), p(4.0, 4.0)];
        assert_eq!(clip_path(&inside, BOX), [inside.to_vec()]);
        assert!(clip_path(&[p(-5.0, 2.0), p(2.0, -6.0)], BOX).is_empty());
        assert!(clip_path(&[p(-5.0, -2.0), p(20.0, -2.0)], BOX).is_empty());
    }

    #[test]
    fn fills_are_cut_to_the_box() {
        let big = vec![p(-5.0, -5.0), p(20.0, -5.0), p(20.0, 20.0), p(-5.0, 20.0)];
        let (low, high) = {
            let mut d = Drawing::default();
            d.fill(vec![clip_loop(big, BOX)], Color::BLACK);
            d.bounds().unwrap()
        };
        assert_eq!((low, high), (BOX[0], BOX[1]));
        let away = vec![p(20.0, 0.0), p(30.0, 0.0), p(30.0, 9.0)];
        assert!(clip_loop(away, BOX).is_empty());
    }
}
