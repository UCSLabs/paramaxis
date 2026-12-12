//! The wall tool: straight segments, chains and rectangles.

use paramaxis_core::{
    Document, ElementId, Error, Line2, LocationLine, Point2, Result, Transaction, WallExtent,
    WallPlacement, WallShape,
};

use crate::geometry::{crossing, direction, offset_left, point, vec};
use crate::plan::PlanWall;
use crate::snap::{Request, Snap, SnapOverride, snap};

/// Shortest segment the tool draws.
const MIN_LENGTH: f64 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Line,
    Rectangle,
}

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
    /// Start each segment where the last one ended.
    pub chain: bool,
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
}

impl WallSettings {
    pub fn new(wall_type: ElementId) -> Self {
        Self {
            wall_type,
            shape: Shape::Line,
            chain: true,
            offset: 0.0,
            direction: Direction::Height,
            to_level: None,
            unconnected_height: 3000.0,
            base_offset: 0.0,
            top_offset: 0.0,
            location_line: LocationLine::default(),
            room_bounding: true,
            structural: false,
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
}

impl WallTool {
    pub fn new(settings: WallSettings) -> Self {
        Self {
            settings,
            flipped: false,
            chain: None,
            snap: None,
            override_next: None,
            typed: String::new(),
            preview: vec![],
        }
    }

    // ---- What to show ----

    pub fn prompt(&self) -> &'static str {
        match (&self.chain, self.settings.shape) {
            (None, Shape::Line) => "Click the start of the wall. Esc exits the tool.",
            (None, Shape::Rectangle) => "Click the first corner. Esc exits the tool.",
            (Some(_), Shape::Line) => {
                "Click the end of the wall, or type a length and press Enter. Space flips it."
            }
            (Some(_), Shape::Rectangle) => "Click the opposite corner. Space flips the walls.",
        }
    }

    pub fn snap(&self) -> Option<Snap> {
        self.snap
    }

    /// Start of the segment being drawn.
    pub fn start(&self) -> Option<Point2> {
        self.chain.as_ref().map(|c| c.from)
    }

    /// Where the next click would end the segment.
    pub fn target(&self) -> Option<Point2> {
        let (from, snap) = (self.start()?, self.snap?.point);
        let Some(length) = parse_length(&self.typed) else {
            return Some(snap);
        };
        let towards = direction(Line2::new(from, snap));
        Some(point(vec(from) + towards * length))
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
        let first = self
            .chain
            .iter()
            .filter_map(|c| c.segments.first().map(|s| s.drawn.start))
            .collect::<Vec<_>>();
        let grids: Vec<_> = doc.grids().into_iter().map(|(_, line)| line).collect();
        self.snap = Some(snap(
            walls,
            &Request {
                at: pointer.at,
                from: self.start(),
                tolerance: pointer.reach,
                // Shift would flatten a rectangle.
                orthogonal: pointer.orthogonal && self.settings.shape == Shape::Line,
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
        let (Some(chain), Some(target)) = (&self.chain, self.target()) else {
            return;
        };
        // Built for real, measured, then rolled back when `t` is dropped, so
        // the preview cannot differ from the result.
        let mut t = doc.begin("Preview");
        if let Ok(ids) = self.build(&mut t, chain, target) {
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
        let drawing = self.chain.is_some() && self.settings.shape == Shape::Line;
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
        self.snap = None;
        self.override_next = None;
        self.typed.clear();
        self.preview.clear();
    }

    // ---- Building ----

    fn commit(&mut self, doc: &mut Document) -> Result<Clicked> {
        let (Some(chain), Some(target)) = (&self.chain, self.target()) else {
            return Ok(Clicked::Ignored);
        };
        let drawn = Line2::new(chain.from, target);
        let too_short = match self.settings.shape {
            Shape::Line => drawn.length() < MIN_LENGTH,
            Shape::Rectangle => {
                let size = (vec(target) - vec(chain.from)).abs();
                size.min_element() < MIN_LENGTH
            }
        };
        if too_short {
            return Ok(Clicked::Ignored);
        }
        let name = match self.settings.shape {
            Shape::Line => "Wall - Line",
            Shape::Rectangle => "Wall - Rectangle",
        };
        let ids = doc.transact(name, |t| self.build(t, chain, target))?;

        let closed = chain.closes_at(target);
        if self.settings.shape == Shape::Rectangle || !self.settings.chain || closed {
            self.restart();
        } else if let Some(chain) = &mut self.chain {
            chain.from = target;
            chain.segments.push(Segment {
                wall: ids[0],
                drawn,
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
        target: Point2,
    ) -> Result<Vec<ElementId>> {
        let drawn = Line2::new(chain.from, target);
        match self.settings.shape {
            Shape::Line => self.build_segment(t, chain, drawn).map(|id| vec![id]),
            Shape::Rectangle => rectangle(drawn, self.outward())
                .into_iter()
                .map(|line| {
                    let placement = self.settings.placement(chain.level, line, self.flipped);
                    t.create_wall(&placement)
                })
                .collect(),
        }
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
        let mut line = offset_left(drawn, self.outward());
        let offset_of = |s: &Segment| {
            let offset = left_offset(self.settings.offset, s.flipped);
            offset_left(s.drawn, offset)
        };
        if self.settings.offset != 0.0 {
            if let Some(last) = chain.segments.last()
                && let Some(corner) = corner(offset_of(last), line, drawn.start)
            {
                line.start = corner;
                move_end(t, last.wall, End::Finish, corner)?;
            }
            if let Some(first) = chain
                .segments
                .first()
                .filter(|_| chain.closes_at(drawn.end))
                && let Some(corner) = corner(line, offset_of(first), drawn.end)
            {
                line.end = corner;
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
    let mut line = t.wall_geometry(wall)?.location_line;
    match end {
        End::Start => line.start = to,
        End::Finish => line.end = to,
    }
    t.set_wall_line(wall, line)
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
    let meet = crossing(a, b)?;
    (meet.distance(vec(drawn)) <= shift * 10.0).then(|| point(meet))
}

/// The four sides of a rectangle, clockwise so that its left is the outside,
/// grown by `outward` on every side.
fn rectangle(diagonal: Line2, outward: f64) -> [Line2; 4] {
    let (a, b) = (vec(diagonal.start), vec(diagonal.end));
    let low = a.min(b) - outward;
    let high = a.max(b) + outward;
    let corners = [
        Point2::new(low.x, low.y),
        Point2::new(low.x, high.y),
        Point2::new(high.x, high.y),
        Point2::new(high.x, low.y),
    ];
    std::array::from_fn(|i| Line2::new(corners[i], corners[(i + 1) % 4]))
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
