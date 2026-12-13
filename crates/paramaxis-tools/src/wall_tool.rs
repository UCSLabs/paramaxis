//! The wall tool: chains of straight and curved segments, and closed shapes.

use paramaxis_core::{
    Document, ElementId, Error, Line2, LocationLine, Point2, Result, Transaction, WallExtent,
    WallPlacement, WallShape,
};

use crate::geometry::{rounded, rounded_run, vec};
use crate::pick::{lines_on, picked_at};
use crate::plan::{PlanWall, guides};
use crate::shapes::{Drawn, Shape, offset_loop, tangent_at};
use crate::snap::{Request, Snap, SnapOverride, snap};

/// Shortest segment the tool draws.
const MIN_LENGTH: f64 = 1.0;

/// Which way a wall runs from the level it is drawn on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Height,
    Depth,
}

/// Options that apply to the next wall and persist between uses of the tool.
#[derive(Debug, Clone, PartialEq)]
pub struct WallSettings {
    pub wall_type: ElementId,
    pub shape: Shape,
    /// Number of sides of a polygon.
    pub sides: u32,
    /// Start each segment where the last one ended.
    pub chain: bool,
    /// Whether clicks pick lines that are there already, to build along.
    pub picking: bool,
    /// Whether corners are rounded, and how much.
    pub rounds: bool,
    pub radius: f64,
    /// Distance from the drawn line to the location line, positive towards the exterior.
    pub offset: f64,
    pub direction: Direction,
    /// The level the wall runs to, or `None` for an explicit height.
    pub to_level: Option<ElementId>,
    pub unconnected_height: f64,
    pub base_offset: f64,
    /// Ignored unless the wall runs to a level.
    pub top_offset: f64,
    pub location_line: LocationLine,
    pub room_bounding: bool,
    pub structural: bool,
    /// Whether the ends join the walls that they meet.
    pub joins: bool,
}

impl WallSettings {
    pub fn new(wall_type: ElementId) -> Self {
        Self {
            wall_type,
            shape: Shape::Line,
            sides: 6,
            chain: true,
            picking: false,
            rounds: false,
            radius: 1000.0,
            offset: 0.0,
            direction: Direction::Height,
            to_level: None,
            unconnected_height: 3000.0,
            base_offset: 0.0,
            top_offset: 0.0,
            location_line: LocationLine::default(),
            room_bounding: true,
            structural: false,
            joins: true,
        }
    }

    fn placement(&self, level: ElementId, line: Line2, flipped: bool) -> WallPlacement {
        let extent = match (self.direction, self.to_level) {
            (Direction::Height, Some(to)) => WallExtent::UpToLevel(to),
            (Direction::Height, None) => WallExtent::Up(self.unconnected_height),
            (Direction::Depth, Some(to)) => WallExtent::DownToLevel(to),
            (Direction::Depth, None) => WallExtent::Down(self.unconnected_height),
        };
        WallPlacement {
            base_offset: self.base_offset,
            top_offset: self.to_level.map_or(0.0, |_| self.top_offset),
            location_line: self.location_line,
            flipped,
            room_bounding: self.room_bounding,
            structural: self.structural,
            joins: self.joins,
            ..WallPlacement::new(self.wall_type, level, line, extent)
        }
    }
}

/// The pointer in model coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pointer {
    pub at: Point2,
    /// How far object snaps reach, so about 10 pixels at the current zoom.
    pub reach: f64,
    /// Shift is held: draw only horizontally or vertically.
    pub orthogonal: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Clicked {
    /// The first point is set.
    Started,
    Placed(Vec<ElementId>),
    /// Too short to be a wall.
    Ignored,
}

/// A segment already placed in the current chain.
#[derive(Debug, Clone, Copy)]
struct Segment {
    wall: ElementId,
    /// The line as clicked, before any offset.
    drawn: Line2,
    flipped: bool,
}

#[derive(Debug, Clone)]
struct Chain {
    level: ElementId,
    /// Where the next segment starts.
    from: Point2,
    /// The second click of a shape that takes three.
    second: Option<Point2>,
    /// Which way to carry on from `from`, for a tangent arc.
    tangent: Option<(f64, f64)>,
    segments: Vec<Segment>,
}

#[derive(Debug)]
pub struct WallTool {
    pub settings: WallSettings,
    /// Whether new walls have their exterior on the right of the drawn line.
    flipped: bool,
    chain: Option<Chain>,
    snap: Option<Snap>,
    override_next: Option<SnapOverride>,
    typed: String,
    preview: Vec<WallShape>,
    /// Whether lines are picked with all that follow on from them.
    run: bool,
    /// What is under the pointer when picking, with the level it is on.
    picked: Option<(ElementId, Vec<Line2>)>,
}

impl WallTool {
    pub fn new(settings: WallSettings) -> Self {
        Self {
            settings: WallSettings {
                picking: false,
                ..settings
            },
            flipped: false,
            chain: None,
            snap: None,
            override_next: None,
            typed: String::new(),
            preview: vec![],
            run: false,
            picked: None,
        }
    }

    // ---- What to show ----

    pub fn prompt(&self) -> &'static str {
        match (&self.chain, self.settings.shape) {
            _ if self.settings.picking => {
                "Click a line or an edge to build along it. Tab takes all that follow on from it, and Space flips the wall."
            }
            (None, Shape::Line) => "Click the start of the wall. Esc exits the tool.",
            (Some(_), Shape::Line) => {
                "Click the end of the wall, or type a length and press Enter. Space flips it."
            }
            (None, shape) => shape.prompt(0),
            (Some(chain), shape) => shape.prompt(1 + usize::from(chain.second.is_some())),
        }
    }

    pub fn snap(&self) -> Option<Snap> {
        self.snap
    }

    /// Start of the segment being drawn.
    pub fn start(&self) -> Option<Point2> {
        self.chain.as_ref().map(|c| c.from)
    }

    /// What is being drawn, with the pointer as its last point.
    fn drawn(&self, chain: &Chain) -> Option<Drawn> {
        Some(Drawn {
            shape: self.settings.shape,
            from: chain.from,
            second: chain.second,
            through: vec![],
            to: self.snap?.point,
            sides: self.settings.sides,
            typed: parse_length(&self.typed),
            tangent: chain.tangent,
        })
    }

    /// Where the next click would be.
    pub fn target(&self) -> Option<Point2> {
        Some(self.drawn(self.chain.as_ref()?)?.target())
    }

    /// The size of what is being drawn, or what has been typed for it.
    pub fn size(&self) -> Option<String> {
        if !self.typed.is_empty() {
            return Some(format!("{}|", self.typed));
        }
        Some(self.drawn(self.chain.as_ref()?)?.size())
    }

    pub fn preview(&self) -> &[WallShape] {
        &self.preview
    }

    /// Length typed so far.
    pub fn typed(&self) -> &str {
        &self.typed
    }

    /// The level being drawn on, once drawing has begun.
    pub fn level(&self) -> Option<ElementId> {
        self.chain.as_ref().map(|c| c.level)
    }

    // ---- Input ----

    /// Updates the snap and preview. The document comes back unchanged.
    pub fn pointer(
        &mut self,
        doc: &mut Document,
        level: ElementId,
        walls: &[PlanWall],
        pointer: Pointer,
    ) {
        if self.level().is_some_and(|l| l != level) {
            // Moving to another plan starts afresh there.
            self.restart();
        }
        self.picked = None;
        if self.settings.picking {
            (self.snap, self.chain) = (None, None);
            let found = lines_on(doc, (None, level), walls, pointer, None);
            let found = picked_at(&found, pointer, self.settings.offset, &mut self.run);
            self.picked = (!found.is_empty()).then_some((level, found));
            self.refresh_preview(doc);
            return;
        }
        let first = self
            .chain
            .iter()
            .filter_map(|c| c.segments.first().map(|s| s.drawn.start))
            .collect::<Vec<_>>();
        let grids = guides(doc, Some(level), pointer);
        // The last click of an arc between two ends only says how far it bends.
        let shape = self.settings.shape;
        let second = self.chain.as_ref().and_then(|c| c.second);
        let across = matches!(shape, Shape::EndsArc | Shape::Ellipse | Shape::HalfEllipse);
        let bending = across && second.is_some();
        self.snap = Some(snap(
            walls,
            &Request {
                at: pointer.at,
                from: self.start().filter(|_| !bending),
                tolerance: pointer.reach,
                // Shift would flatten a rectangle.
                orthogonal: pointer.orthogonal && shape != Shape::Rectangle,
                rectangle: self.settings.shape == Shape::Rectangle,
                mode: self.override_next,
                points: &first,
                lines: &grids,
            },
        ));
        self.refresh_preview(doc);
    }

    /// Recomputes the preview, as after a setting changes.
    pub fn refresh_preview(&mut self, doc: &mut Document) {
        self.preview.clear();
        if let Some((level, lines)) = &self.picked {
            let mut t = doc.begin("Preview");
            if let Ok(ids) = self.build_along(&mut t, *level, lines) {
                let walls = ids.iter().map(|id| t.wall_shape(*id));
                self.preview = walls.filter_map(Result::ok).collect();
            }
            return;
        }
        let Some((chain, drawn)) = self.chain.as_ref().and_then(|c| Some((c, self.drawn(c)?)))
        else {
            return;
        };
        if !drawn.is_last() {
            return;
        }
        // Built for real, measured, then rolled back when `t` is dropped, so
        // the preview cannot differ from the result.
        let mut t = doc.begin("Preview");
        if let Ok(ids) = self.build(&mut t, chain, &drawn.lines()) {
            let walls = ids.iter().map(|id| t.wall_shape(*id));
            self.preview = walls.filter_map(Result::ok).collect();
        }
    }

    pub fn click(
        &mut self,
        doc: &mut Document,
        level: ElementId,
        walls: &[PlanWall],
        pointer: Pointer,
    ) -> Result<Clicked> {
        // A click can arrive without a move to its position first.
        self.pointer(doc, level, walls, pointer);
        if let Some((level, lines)) = self.picked.take() {
            let ids = doc.transact("Wall - Pick Lines", |t| self.build_along(t, level, &lines))?;
            self.run = false;
            self.preview.clear();
            return Ok(Clicked::Placed(ids));
        }
        let Some(snap) = self.snap else {
            return Ok(Clicked::Ignored);
        };
        if self.chain.is_some() {
            return self.commit(doc);
        }
        self.override_next = None;
        self.chain = Some(Chain {
            level,
            from: snap.point,
            second: None,
            tangent: walls
                .iter()
                .find_map(|w| tangent_at(w.location_line, snap.point)),
            segments: vec![],
        });
        Ok(Clicked::Started)
    }

    /// Enter: places a segment of the typed length.
    pub fn enter(&mut self, doc: &mut Document) -> Result<Clicked> {
        if self.typed.is_empty() {
            return Ok(Clicked::Ignored);
        }
        if parse_length(&self.typed).is_none() {
            let typed = std::mem::take(&mut self.typed);
            return Err(Error::InvalidValue(format!("{typed:?} is not a length")));
        }
        self.commit(doc)
    }

    /// Adds to the typed length. Returns whether the character was used.
    pub fn type_char(&mut self, doc: &mut Document, c: char) -> bool {
        let drawing = self.chain.is_some() && self.settings.shape != Shape::Rectangle;
        let unit = c == 'm' && !self.typed.is_empty();
        if !drawing || !(c.is_ascii_digit() || c == '.' || unit) {
            return false;
        }
        self.typed.push(c);
        self.refresh_preview(doc);
        true
    }

    pub fn backspace(&mut self, doc: &mut Document) {
        self.typed.pop();
        self.refresh_preview(doc);
    }

    /// Space: swaps the exterior and interior sides.
    pub fn flip(&mut self, doc: &mut Document) {
        self.flipped = !self.flipped;
        self.refresh_preview(doc);
    }

    /// Picks a whole run of lines rather than one, or goes back to one. Returns
    /// false if there is nothing to pick.
    pub fn switch_run(&mut self) -> bool {
        let picks = self.settings.picking && self.picked.is_some();
        self.run ^= picks;
        picks
    }

    /// Applies to the next click only.
    pub fn override_snap(&mut self, mode: SnapOverride) {
        self.override_next = Some(mode);
    }

    /// Ends the chain. Returns false if there was none, so the tool should exit.
    pub fn escape(&mut self) -> bool {
        let was_drawing = self.chain.is_some();
        self.restart();
        was_drawing
    }

    /// Forgets the chain but keeps the settings, as after an undo.
    pub fn restart(&mut self) {
        self.chain = None;
        self.picked = None;
        self.snap = None;
        self.override_next = None;
        self.typed.clear();
        self.preview.clear();
    }

    // ---- Building ----

    fn commit(&mut self, doc: &mut Document) -> Result<Clicked> {
        let Some((chain, drawn)) = self.chain.as_ref().and_then(|c| Some((c, self.drawn(c)?)))
        else {
            return Ok(Clicked::Ignored);
        };
        let lines = drawn.lines();
        if lines.iter().any(|l| l.length() < MIN_LENGTH) {
            return Ok(Clicked::Ignored);
        }
        if !drawn.is_last() {
            let second = drawn.target();
            if let Some(chain) = &mut self.chain {
                chain.second = Some(second);
            }
            self.override_next = None;
            self.typed.clear();
            return Ok(Clicked::Started);
        }
        let name = format!("Wall - {}", drawn.shape.name());
        let ids = doc.transact(&name, |t| self.build(t, chain, &lines))?;

        let line = lines[lines.len() - 1];
        let closed = chain.closes_at(line.end);
        if !drawn.shape.chains() || !self.settings.chain || closed {
            self.restart();
        } else if let Some(chain) = &mut self.chain {
            chain.from = line.end;
            chain.second = None;
            chain.tangent = Some(line.direction_at(line.length()));
            chain.segments.push(Segment {
                wall: ids[0],
                drawn: line,
                flipped: self.flipped,
            });
            self.override_next = None;
            self.typed.clear();
            self.preview.clear();
        }
        Ok(Clicked::Placed(ids))
    }

    fn build(
        &self,
        t: &mut Transaction<'_>,
        chain: &Chain,
        lines: &[Line2],
    ) -> Result<Vec<ElementId>> {
        if let ([line], false) = (lines, self.settings.shape.is_closed()) {
            let new = self.build_segment(t, chain, *line)?;
            let mut made = vec![new];
            if self.settings.rounds {
                let last = chain.segments.last().map(|s| s.wall);
                made.extend(self.round(t, last, Some(new))?);
                let first = chain.segments.first().filter(|_| chain.closes_at(line.end));
                made.extend(self.round(t, Some(new), first.map(|s| s.wall))?);
            }
            return Ok(made);
        }
        let mut lines = offset_loop(lines, self.outward());
        if self.settings.rounds {
            lines = rounded_run(lines, self.settings.radius);
        }
        lines
            .into_iter()
            .map(|line| {
                let placement = self.settings.placement(chain.level, line, self.flipped);
                t.create_wall(&placement)
            })
            .collect()
    }

    /// Builds a wall on each of the lines that were picked.
    fn build_along(
        &self,
        t: &mut Transaction<'_>,
        level: ElementId,
        lines: &[Line2],
    ) -> Result<Vec<ElementId>> {
        let placed = lines
            .iter()
            .map(|line| self.settings.placement(level, *line, self.flipped));
        placed.map(|p| t.create_wall(&p)).collect()
    }

    /// Rounds the corner where one wall ends and another starts, if there is
    /// room, with a wall between them.
    fn round(
        &self,
        t: &mut Transaction<'_>,
        from: Option<ElementId>,
        to: Option<ElementId>,
    ) -> Result<Option<ElementId>> {
        let Some((from, to)) = from.zip(to) else {
            return Ok(None);
        };
        let [a, b] = [from, to].map(|id| t.wall_geometry(id).map(|g| g.location_line));
        let Some(([a, b], arc)) = rounded(a?, b?, self.settings.radius) else {
            return Ok(None);
        };
        t.set_wall_line(from, a)?;
        t.set_wall_line(to, b)?;
        t.create_wall_like(to, arc).map(Some)
    }

    /// The offset as a distance to the left of the drawing direction.
    fn outward(&self) -> f64 {
        left_offset(self.settings.offset, self.flipped)
    }

    /// Places one segment. With an offset, the corners it shares with its
    /// neighbours in the chain move to where the offset lines meet.
    fn build_segment(
        &self,
        t: &mut Transaction<'_>,
        chain: &Chain,
        drawn: Line2,
    ) -> Result<ElementId> {
        let mut line = drawn.offset_left(self.outward());
        let offset_of = |s: &Segment| {
            let offset = left_offset(self.settings.offset, s.flipped);
            s.drawn.offset_left(offset)
        };
        if self.settings.offset != 0.0 {
            if let Some(last) = chain.segments.last()
                && let Some(corner) = corner(offset_of(last), line, drawn.start)
            {
                line = line.with_end(0, corner);
                move_end(t, last.wall, End::Finish, corner)?;
            }
            if let Some(first) = chain
                .segments
                .first()
                .filter(|_| chain.closes_at(drawn.end))
                && let Some(corner) = corner(line, offset_of(first), drawn.end)
            {
                line = line.with_end(1, corner);
                move_end(t, first.wall, End::Start, corner)?;
            }
        }
        t.create_wall(&self.settings.placement(chain.level, line, self.flipped))
    }
}

impl Chain {
    /// Whether a segment ending at `target` would complete a loop.
    fn closes_at(&self, target: Point2) -> bool {
        let start = self.segments.first().map(|s| vec(s.drawn.start));
        self.segments.len() >= 2 && start.is_some_and(|s| s.distance(vec(target)) < 1e-3)
    }
}

enum End {
    Start,
    Finish,
}

fn move_end(t: &mut Transaction<'_>, wall: ElementId, end: End, to: Point2) -> Result<()> {
    let line = t.wall_geometry(wall)?.location_line;
    let end = match end {
        End::Start => 0,
        End::Finish => 1,
    };
    t.set_wall_line(wall, line.with_end(end, to))
}

fn left_offset(offset: f64, flipped: bool) -> f64 {
    if flipped { -offset } else { offset }
}

/// Where two offset lines meet, unless the angle is so sharp that the corner
/// would shoot far past the one that was drawn.
fn corner(a: Line2, b: Line2, drawn: Point2) -> Option<Point2> {
    let shift = vec(a.end)
        .distance(vec(drawn))
        .max(vec(b.start).distance(vec(drawn)));
    let meet = a.crossing(b, drawn)?;
    (vec(meet).distance(vec(drawn)) <= shift * 10.0).then_some(meet)
}

/// Reads a typed length: millimetres unless it ends in `m`.
pub(crate) fn parse_length(typed: &str) -> Option<f64> {
    let (number, scale) = if let Some(mm) = typed.strip_suffix("mm") {
        (mm, 1.0)
    } else if let Some(m) = typed.strip_suffix('m') {
        (m, 1000.0)
    } else {
        (typed, 1.0)
    };
    let length = number.parse::<f64>().ok()? * scale;
    (length.is_finite() && length > 0.0).then_some(length)
}
