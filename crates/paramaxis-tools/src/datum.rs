//! Tools for the things buildings are set out from: grids, sections and levels.

use std::collections::BTreeSet;

use paramaxis_core::{Document, ElementId, Error, Line2, Point2, Result};

use crate::geometry::{point, vec};
use crate::pick::{lines_on, picked_at};
use crate::plan::{PlanWall, guides};
use crate::shapes::{Drawn, Shape};
use crate::snap::{Request, Snap, SnapOverride, length_increment, snap};
use crate::wall_tool::{Pointer, parse_length};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Grid,
    Section,
    /// An upright plane to draw and measure from.
    Plane,
    /// Where to divide parts.
    Divider,
    /// Bounds rooms where there is no wall.
    Separator,
}

/// How far a new section sees.
const SECTION_DEPTH: f64 = 10_000.0;
/// How far grids and reference planes go past the ends of what they are picked
/// from, unless there are others beside them to be level with.
const PAST: f64 = 1500.0;

/// Draws a grid or a section between two points in a plan.
#[derive(Debug)]
pub struct LineTool {
    pub kind: LineKind,
    /// Straight, or for grids an arc.
    shape: Shape,
    from: Option<Point2>,
    /// The second click of an arc.
    second: Option<Point2>,
    snap: Option<Snap>,
    override_next: Option<SnapOverride>,
    typed: String,
    /// The plan being drawn on.
    level: Option<ElementId>,
    /// Of the plan, if it is an area plan. Separators then bound its areas.
    pub scheme: Option<ElementId>,
    /// What a dividing line divides.
    pub parts: BTreeSet<ElementId>,
    /// Whether clicks pick lines that are there already, to draw along.
    picking: bool,
    picked: Option<Line2>,
    /// What there is so far of a grid that turns, if it is drawing those.
    joined: Option<Vec<Line2>>,
    /// How far to the left of the clicks it goes, or to the side that the
    /// pointer is on of what is picked.
    pub offset: f64,
}

impl LineTool {
    pub fn new(kind: LineKind) -> Self {
        Self {
            kind,
            shape: Shape::Line,
            from: None,
            second: None,
            snap: None,
            override_next: None,
            typed: String::new(),
            level: None,
            scheme: None,
            parts: BTreeSet::new(),
            picking: false,
            picked: None,
            joined: None,
            offset: 0.0,
        }
    }

    /// Whether it can draw along other lines, and to the side of them.
    pub fn can_pick(&self) -> bool {
        matches!(
            self.kind,
            LineKind::Grid | LineKind::Plane | LineKind::Separator
        )
    }

    /// What it can draw.
    pub fn shapes(&self) -> &'static [Shape] {
        match self.kind {
            // One by its centre does not start where the last part ends.
            LineKind::Grid if self.joined.is_some() => &[Shape::Line, Shape::EndsArc],
            LineKind::Grid => &[Shape::Line, Shape::EndsArc, Shape::CentreArc],
            _ => &[Shape::Line],
        }
    }

    /// What it is drawing, unless it is picking lines.
    pub fn shape(&self) -> Option<Shape> {
        (!self.picking).then_some(self.shape)
    }

    /// The parts so far of a grid that turns. `None` if each is one line.
    pub fn joined(&self) -> Option<&[Line2]> {
        self.joined.as_deref()
    }

    /// Whether to draw grids that turn, which go on until they are finished.
    pub fn set_joined(&mut self, on: bool) {
        self.set_picking(false);
        self.joined = (on && self.kind == LineKind::Grid).then(Vec::new);
        if !self.shapes().contains(&self.shape) {
            self.shape = Shape::Line;
        }
    }

    /// Makes a grid of the parts so far.
    pub fn finish(&mut self, doc: &mut Document) -> Result<Option<ElementId>> {
        let parts = self.joined.clone().unwrap_or_default();
        if parts.is_empty() {
            return Ok(None);
        }
        let made = doc.transact("Grid", |t| t.create_jointed_grid(None, &parts))?;
        self.escape();
        Ok(Some(made))
    }

    pub fn set_shape(&mut self, shape: Shape) {
        if self.joined.as_ref().is_some_and(|parts| !parts.is_empty()) {
            // The next part goes on from the last, as whatever it is to be.
            if self.shapes().contains(&shape) {
                (self.shape, self.second) = (shape, None);
            }
            return;
        }
        self.set_picking(false);
        if self.shapes().contains(&shape) {
            self.shape = shape;
        }
    }

    pub fn is_picking(&self) -> bool {
        self.picking
    }

    pub fn set_picking(&mut self, on: bool) {
        self.escape();
        self.picking = on && self.can_pick();
        if self.picking {
            self.joined = None;
        }
    }

    /// Others like the one being drawn.
    fn others(&self, doc: &Document) -> Vec<Line2> {
        let all = match self.kind {
            LineKind::Grid => doc.grids(),
            LineKind::Plane => doc.reference_planes(),
            _ => vec![],
        };
        all.into_iter().map(|(_, line)| line).collect()
    }

    /// The line to draw along one that is picked. Grids and planes end level
    /// with the last one that is parallel, and go the same way.
    fn along(&self, doc: &Document, line: Line2) -> Line2 {
        if self.kind == LineKind::Separator {
            return line;
        }
        if let Some((_, radius)) = line.circle() {
            // Past its ends as well, unless they would nearly meet.
            let long = line.length() + 2.0 * PAST;
            return match long < 0.9 * std::f64::consts::TAU * radius {
                true => line.part(-PAST, line.length() + PAST),
                false => line,
            };
        }
        let (from, way) = (vec(line.start), vec(line.end) - vec(line.start));
        let way = way.normalize_or_zero();
        let parallel = |l: &Line2| {
            let other = (vec(l.end) - vec(l.start)).normalize_or_zero();
            !l.is_arc() && way.perp_dot(other).abs() < 1e-6
        };
        let at = |d: f64| point(from + way * d);
        if let Some(other) = self.others(doc).into_iter().rfind(parallel) {
            let reach = |p: Point2| (vec(p) - from).dot(way);
            return Line2::new(at(reach(other.start)), at(reach(other.end)));
        }
        let long = Line2::new(at(-PAST), at(line.length() + PAST));
        // Names are at the top or on the left.
        let is_usual = match way.y.abs() > 1e-6 {
            true => way.y > 0.0,
            false => way.x < 0.0,
        };
        if is_usual { long } else { long.reversed() }
    }

    pub fn prompt(&self) -> &'static str {
        if self.picking {
            return "Click a line or edge to draw along it. With an offset, the side the pointer is on counts.";
        }
        if self.joined().is_some_and(|parts| !parts.is_empty()) && self.second.is_none() {
            return "Click where the next part ends. Enter, or a click on the last point, finishes the grid.";
        }
        if self.shape != Shape::Line {
            let clicks = usize::from(self.from.is_some()) + usize::from(self.second.is_some());
            return self.shape.prompt(clicks);
        }
        match (self.kind, self.from) {
            (LineKind::Grid, None) => "Click the start of the grid line.",
            (LineKind::Grid, Some(_)) => "Click the end of the grid line, or type a length.",
            (LineKind::Plane, None) => "Click where the reference plane starts.",
            (LineKind::Plane, Some(_)) => {
                "Click another point on it, or type a length. It carries on past both."
            }
            (LineKind::Divider, None) => "Click where the dividing line starts.",
            (LineKind::Divider, Some(_)) => {
                "Click another point on it. It carries on past both, through the selected parts."
            }
            (LineKind::Separator, None) => "Click the start of the line between rooms.",
            (LineKind::Separator, Some(_)) => "Click the end of the line, or type a length.",
            (LineKind::Section, None) => "Click where the section starts.",
            (LineKind::Section, Some(_)) => {
                "Click where it ends. It looks to the left of the way you draw it."
            }
        }
    }

    pub fn snap(&self) -> Option<Snap> {
        self.snap
    }

    pub fn typed(&self) -> &str {
        &self.typed
    }

    fn drawn(&self) -> Option<Drawn> {
        Some(Drawn {
            shape: self.shape,
            from: self.from?,
            second: self.second,
            through: vec![],
            to: self.snap?.point,
            sides: 0,
            typed: parse_length(&self.typed),
            tangent: None,
        })
    }

    /// The size of what is being drawn, or what is typed for it.
    pub fn size(&self) -> Option<String> {
        match self.typed.is_empty() {
            true => Some(self.drawn()?.size()),
            false => Some(format!("{}|", self.typed)),
        }
    }

    /// The line a click would draw.
    pub fn preview(&self) -> Option<Line2> {
        if self.picking {
            return self.picked;
        }
        let drawn = self.drawn()?;
        let line = *drawn.lines().first()?;
        if self.joined.is_some() || self.offset == 0.0 || line.length() < 1.0 || !drawn.is_last() {
            return Some(line);
        }
        Some(line.offset_left(self.offset))
    }

    pub fn pointer(
        &mut self,
        doc: &Document,
        level: ElementId,
        walls: &[PlanWall],
        pointer: Pointer,
    ) {
        self.level = Some(level);
        if self.picking {
            let mut lines = lines_on(doc, (None, level), walls, pointer, None);
            let curves = self.kind == LineKind::Grid;
            lines.retain(|(_, line)| curves || !line.is_arc());
            let found = picked_at(&lines, pointer, self.offset, &mut false);
            self.picked = found.first().map(|line| self.along(doc, *line));
            return;
        }
        let grids = guides(doc, Some(level), pointer);
        self.snap = Some(snap(
            walls,
            &Request {
                at: pointer.at,
                // The third click of an arc by its ends only bends it.
                from: self
                    .from
                    .filter(|_| self.second.is_none() || self.shape == Shape::CentreArc),
                tolerance: pointer.reach,
                orthogonal: pointer.orthogonal,
                rectangle: false,
                mode: self.override_next,
                points: &[],
                lines: &grids,
            },
        ));
    }

    /// Returns the new element once both ends are set.
    pub fn click(
        &mut self,
        doc: &mut Document,
        level: ElementId,
        walls: &[PlanWall],
        pointer: Pointer,
    ) -> Result<Option<ElementId>> {
        self.pointer(doc, level, walls, pointer);
        self.override_next = None;
        if self.picking {
            let Some(line) = self.picked else {
                return Ok(None);
            };
            let off = |p: Point2, l: &Line2| l.left_of(p).abs();
            let places = [line.start, line.at(line.length() / 2.0), line.end];
            let over = |l: &Line2| places.iter().all(|p| off(*p, l) < 1.0);
            if self.others(doc).iter().any(over) {
                let why = "there is one there already; type an offset to draw beside it";
                return Err(Error::InvalidValue(why.into()));
            }
            return self.place(doc);
        }
        if self.from.is_some() {
            return self.place(doc);
        }
        self.from = self.snap.map(|s| s.point);
        Ok(None)
    }

    fn place(&mut self, doc: &mut Document) -> Result<Option<ElementId>> {
        if !self.picking
            && let Some(drawn) = self.drawn()
            && !drawn.is_last()
        {
            let to = drawn.target();
            if vec(to).distance(vec(drawn.from)) < 1.0 {
                return self.finish(doc);
            }
            self.second = Some(to);
            self.typed.clear();
            return Ok(None);
        }
        let Some(line) = self.preview().filter(|l| l.length() >= 1.0) else {
            // A second click on the same place, which is how runs end.
            return self.finish(doc);
        };
        if let Some(parts) = &mut self.joined {
            parts.push(line);
            (self.from, self.second) = (Some(line.end), None);
            self.typed.clear();
            return Ok(None);
        }
        let Some(level) = self.level else {
            return Ok(None);
        };
        let made = match self.kind {
            LineKind::Separator => {
                let scheme = self.scheme;
                doc.transact("Boundary Line", |t| t.create_boundary(level, scheme, line))
            }
            LineKind::Grid => doc.transact("Grid", |t| t.create_grid(None, line)),
            LineKind::Plane => {
                doc.transact("Reference Plane", |t| t.create_reference_plane(None, line))
            }
            LineKind::Divider => {
                // Some may have gone since, by undoing.
                self.parts.retain(|id| doc.category(*id).is_ok());
                let made = doc.transact("Divide Parts", |t| t.divide_parts(&self.parts, line));
                // Another line divides all of them again.
                made.map(|made| {
                    self.parts.extend(&made);
                    made[0]
                })
            }
            LineKind::Section => doc.transact("Section", |t| t.create_section(line, SECTION_DEPTH)),
        }?;
        self.escape();
        Ok(Some(made))
    }

    pub fn enter(&mut self, doc: &mut Document) -> Result<Option<ElementId>> {
        if self.typed.is_empty() {
            return self.finish(doc);
        }
        if parse_length(&self.typed).is_none() {
            let typed = std::mem::take(&mut self.typed);
            return Err(Error::InvalidValue(format!("{typed:?} is not a length")));
        }
        self.place(doc)
    }

    pub fn type_char(&mut self, c: char) -> bool {
        let unit = c == 'm' && !self.typed.is_empty();
        let used = self.from.is_some() && (c.is_ascii_digit() || c == '.' || unit);
        if used {
            self.typed.push(c);
        }
        used
    }

    /// Takes back a character, or else the last part of a grid that turns.
    pub fn backspace(&mut self) {
        if self.typed.pop().is_some() || self.second.take().is_some() {
            return;
        }
        if let Some(last) = self.joined.as_mut().and_then(Vec::pop) {
            self.from = Some(last.start);
        }
    }

    pub fn override_snap(&mut self, mode: SnapOverride) {
        self.override_next = Some(mode);
    }

    /// Forgets the first point. Returns false if there was none.
    pub fn escape(&mut self) -> bool {
        let was_drawing = self.from.is_some();
        *self = Self {
            parts: std::mem::take(&mut self.parts),
            picking: self.picking,
            shape: self.shape,
            joined: self.joined.take().map(|_| vec![]),
            offset: self.offset,
            ..Self::new(self.kind)
        };
        was_drawing
    }
}

/// Adds levels in an elevation or section.
#[derive(Debug, Default)]
pub struct LevelTool {
    at: Option<f64>,
    typed: String,
}

impl LevelTool {
    pub fn prompt(&self) -> &'static str {
        "Click to add a level, or type its elevation and press Enter."
    }

    /// Elevation of the level that a click would add.
    pub fn at(&self) -> Option<f64> {
        parse_elevation(&self.typed).or(self.at)
    }

    pub fn typed(&self) -> &str {
        &self.typed
    }

    /// `reach` is about 10 pixels, in millimetres.
    pub fn pointer(&mut self, elevation: f64, reach: f64) {
        self.at = Some(round_elevation(elevation, reach));
    }

    pub fn click(&mut self, doc: &mut Document, elevation: f64, reach: f64) -> Result<ElementId> {
        self.pointer(elevation, reach);
        let at = self.at().unwrap_or(elevation);
        self.typed.clear();
        doc.transact("Level", |t| t.create_level(None, at))
    }

    pub fn enter(&mut self, doc: &mut Document) -> Result<Option<ElementId>> {
        if self.typed.is_empty() {
            return Ok(None);
        }
        let typed = std::mem::take(&mut self.typed);
        let Some(at) = parse_elevation(&typed) else {
            return Err(Error::InvalidValue(format!(
                "{typed:?} is not an elevation"
            )));
        };
        doc.transact("Level", |t| t.create_level(None, at))
            .map(Some)
    }

    pub fn type_char(&mut self, c: char) -> bool {
        let unit = c == 'm' && !self.typed.is_empty();
        let sign = c == '-' && self.typed.is_empty();
        let used = c.is_ascii_digit() || c == '.' || unit || sign;
        if used {
            self.typed.push(c);
        }
        used
    }

    pub fn backspace(&mut self) {
        self.typed.pop();
    }

    pub fn escape(&mut self) -> bool {
        let was_typing = !self.typed.is_empty();
        self.typed.clear();
        was_typing
    }
}

/// An elevation on a round number suited to the zoom.
pub fn round_elevation(elevation: f64, reach: f64) -> f64 {
    let step = length_increment(reach);
    (elevation / step).round() * step
}

/// Like a length, but it may be zero or below.
fn parse_elevation(typed: &str) -> Option<f64> {
    let (sign, size) = match typed.strip_prefix('-') {
        Some(rest) => (-1.0, rest),
        None => (1.0, typed),
    };
    match parse_length(size) {
        Some(v) => Some(sign * v),
        None if size.trim_end_matches('m').parse() == Ok(0.0) => Some(0.0),
        None => None,
    }
}
