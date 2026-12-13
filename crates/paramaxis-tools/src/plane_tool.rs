//! Draws model lines on the work plane, in any view that sees it.

use paramaxis_core::{Document, ElementId, Error, Line2, Point2, Result, Surface, WorkPlane};

use crate::elevation::Plane;
use crate::plan::PlanWall;
use crate::snap::{Snap, SnapOverride};
use crate::stair_tool::find_snap;
use crate::wall_tool::Pointer;

/// What the clicks are the corners of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineShape {
    /// One line after another.
    #[default]
    Chain,
    Rectangle,
    Circle,
}

impl LineShape {
    pub const ALL: [Self; 3] = [Self::Chain, Self::Rectangle, Self::Circle];

    pub fn name(self) -> &'static str {
        match self {
            Self::Chain => "Lines",
            Self::Rectangle => "Rectangle",
            Self::Circle => "Circle",
        }
    }
}

/// Sides that a circle is drawn with.
const SIDES: u32 = 72;

/// Shorter than this is not worth drawing.
const LEAST: f64 = 1.0;

/// The place on a work plane that an upright view shows at `at`.
pub(crate) fn place_in(
    doc: &Document,
    plane: Option<WorkPlane>,
    view: &Plane,
    at: Point2,
) -> Result<(WorkPlane, Point2)> {
    let no = |why: &str| Err(Error::InvalidValue(why.into()));
    let Some(plane) = plane else {
        return no("set a work plane first, for this view to draw on");
    };
    match doc.surface(&plane)? {
        Surface::Flat(_) => no("the work plane is level, so draw on it in a plan"),
        Surface::Upright(line) => match view.meets(line, at.x) {
            Some(along) => Ok((plane, Point2::new(along, at.y))),
            None => no("this view sees the work plane edge on, so use another or the viewer"),
        },
    }
}

#[derive(Debug, Default)]
pub struct ModelLineTool {
    /// What to draw on. Without one, plans draw on their own level.
    pub plane: Option<WorkPlane>,
    pub shape: LineShape,
    pub dashed: bool,
    /// A line style, which has its own say on dashes.
    pub style: Option<ElementId>,
    /// What it was begun on.
    begun: Option<WorkPlane>,
    /// Places on that plane.
    points: Vec<Point2>,
    /// Where the pointer is on the plane, and which plane that was.
    at: Option<(WorkPlane, Point2)>,
    snap: Option<Snap>,
    override_next: Option<SnapOverride>,
}

impl ModelLineTool {
    pub fn new(plane: Option<WorkPlane>) -> Self {
        Self {
            plane,
            ..Self::default()
        }
    }

    pub fn prompt(&self) -> &'static str {
        match (self.shape, self.points.len()) {
            (LineShape::Chain, 0) => "Click where the line starts.",
            (LineShape::Chain, 1) => "Click where it ends.",
            (LineShape::Chain, _) => "Click the next point, or press Enter to finish.",
            (LineShape::Rectangle, 0) => "Click one corner.",
            (LineShape::Rectangle, _) => "Click the opposite corner.",
            (LineShape::Circle, 0) => "Click the middle.",
            (LineShape::Circle, _) => "Click how far out it goes.",
        }
    }

    pub fn snap(&self) -> Option<Snap> {
        self.snap
    }

    pub fn override_snap(&mut self, mode: SnapOverride) {
        self.override_next = Some(mode);
    }

    fn plane_in_plan(&self, level: ElementId) -> WorkPlane {
        let chosen = self.begun.or(self.plane);
        chosen.unwrap_or(WorkPlane::Level(level))
    }

    pub fn pointer(
        &mut self,
        doc: &Document,
        level: ElementId,
        walls: &[PlanWall],
        pointer: Pointer,
    ) {
        (self.at, self.snap) = (None, None);
        let plane = self.plane_in_plan(level);
        if !doc.surface(&plane).is_ok_and(|s| s.is_flat()) {
            return;
        }
        let from = self.points.last().copied();
        let from = from.filter(|_| self.shape != LineShape::Rectangle);
        let snap = find_snap(doc, level, walls, pointer, from, self.override_next);
        self.snap = Some(snap);
        self.at = Some((plane, snap.point));
    }

    pub fn click(
        &mut self,
        doc: &mut Document,
        level: ElementId,
        walls: &[PlanWall],
        pointer: Pointer,
    ) -> Result<Option<ElementId>> {
        self.pointer(doc, level, walls, pointer);
        self.override_next = None;
        match self.at {
            Some((plane, at)) => self.add(doc, plane, at, pointer.reach),
            None => Err(Error::InvalidValue(
                "the work plane is upright, so draw on it in a section, an elevation or the viewer"
                    .into(),
            )),
        }
    }

    /// The pointer has moved over an upright view, to a place across and up.
    pub fn side_pointer(&mut self, doc: &Document, view: &Plane, at: Point2) {
        self.snap = None;
        self.at = place_in(doc, self.begun.or(self.plane), view, at).ok();
    }

    pub fn side_click(
        &mut self,
        doc: &mut Document,
        view: &Plane,
        at: Point2,
        reach: f64,
    ) -> Result<Option<ElementId>> {
        let (plane, at) = place_in(doc, self.begun.or(self.plane), view, at)?;
        self.at = Some((plane, at));
        self.snap = None;
        self.add(doc, plane, at, reach)
    }

    fn add(
        &mut self,
        doc: &mut Document,
        plane: WorkPlane,
        at: Point2,
        reach: f64,
    ) -> Result<Option<ElementId>> {
        self.begun = Some(plane);
        let gap = |p: &Point2| Line2::new(*p, at).length();
        if self.shape != LineShape::Chain && !self.points.is_empty() {
            let points = self.corners(at);
            if points.is_empty() {
                return Ok(None);
            }
            return self.draw(doc, plane, points).map(Some);
        }
        if self.points.len() > 2 && gap(&self.points[0]) <= reach {
            let mut points = self.points.clone();
            points.push(points[0]);
            return self.draw(doc, plane, points).map(Some);
        }
        if self.points.last().is_none_or(|p| gap(p) >= LEAST) {
            self.points.push(at);
        }
        Ok(None)
    }

    fn draw(
        &mut self,
        doc: &mut Document,
        plane: WorkPlane,
        points: Vec<Point2>,
    ) -> Result<ElementId> {
        self.escape();
        let dashed = self.dashed;
        let style = self.style.filter(|s| doc.line_style(*s).is_ok());
        doc.transact("Model Line", |t| {
            let id = t.create_model_line(plane, points, dashed && style.is_none())?;
            t.style_lines(&[id].into(), style)?;
            Ok(id)
        })
    }

    /// Ends a chain of lines.
    pub fn finish(&mut self, doc: &mut Document) -> Result<Option<ElementId>> {
        match self.begun {
            Some(plane) if self.shape == LineShape::Chain && self.points.len() > 1 => {
                let points = std::mem::take(&mut self.points);
                self.draw(doc, plane, points).map(Some)
            }
            _ => Ok(None),
        }
    }

    /// The corners there would be with the next one at a place. None if it
    /// would be too small.
    fn corners(&self, at: Point2) -> Vec<Point2> {
        let Some(&from) = self.points.first() else {
            return vec![];
        };
        let (dx, dy) = (at.x - from.x, at.y - from.y);
        match self.shape {
            LineShape::Chain => {
                let mut points = self.points.clone();
                let far = |p: &Point2| Line2::new(*p, at).length() >= LEAST;
                points.extend(self.points.last().is_some_and(far).then_some(at));
                points
            }
            LineShape::Rectangle if dx.abs() < LEAST || dy.abs() < LEAST => vec![],
            LineShape::Rectangle => {
                let (across, up) = (Point2::new(at.x, from.y), Point2::new(from.x, at.y));
                vec![from, across, at, up, from]
            }
            LineShape::Circle => {
                let (radius, turn) = (dx.hypot(dy), dy.atan2(dx));
                if radius * std::f64::consts::TAU / f64::from(SIDES) < LEAST {
                    return vec![];
                }
                let corner = |i: u32| {
                    let angle = turn + std::f64::consts::TAU * f64::from(i) / f64::from(SIDES);
                    let (sin, cos) = angle.sin_cos();
                    Point2::new(from.x + radius * cos, from.y + radius * sin)
                };
                (0..=SIDES).map(|i| corner(i % SIDES)).collect()
            }
        }
    }

    /// What is being drawn, in plan and by elevation.
    pub fn preview(&self, doc: &Document) -> Vec<(Point2, f64)> {
        let Some(surface) = self.begun.and_then(|p| doc.surface(&p).ok()) else {
            return vec![];
        };
        let at = self.at.filter(|(plane, _)| Some(*plane) == self.begun);
        let at = at.map(|(_, at)| at).or(self.points.last().copied());
        let points = at.map(|at| self.corners(at)).unwrap_or_default();
        points.into_iter().map(|p| surface.locate(p)).collect()
    }

    /// Forgets what has been started. Returns false if nothing was.
    pub fn escape(&mut self) -> bool {
        let busy = !self.points.is_empty();
        self.points.clear();
        self.begun = None;
        busy
    }
}
