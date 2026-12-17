//! Draws model lines on the work plane, in any view that sees it.

use paramaxis_core::{Document, ElementId, Error, Line2, Point2, Result, Surface, WorkPlane};

use crate::draft_tool::pointer_at;
use crate::pen::{Pen, run_of};
use crate::pick::lines_on;
use crate::plan::PlanWall;
use crate::shapes::{Shape, tangent_at};
use crate::snap::{Snap, SnapOverride};
use crate::stair_tool::find_snap_with;
use crate::wall_tool::Pointer;
use paramaxis_core::Plane;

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

/// Where a sight line from an eye meets a surface, as a place on it. Both
/// are in millimetres in the model. `None` if it runs along it or away.
pub fn meet(surface: Surface, eye: [f64; 3], toward: [f64; 3]) -> Option<Point2> {
    let (normal, through) = match surface {
        Surface::Flat(z) => ([0.0, 0.0, 1.0], [0.0, 0.0, z]),
        Surface::Upright(line) => {
            let (x, y) = line.direction_at(0.0);
            ([-y, x, 0.0], [line.start.x, line.start.y, 0.0])
        }
    };
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let facing = dot(normal, toward);
    if facing.abs() < 1e-9 {
        return None;
    }
    let gap = [0, 1, 2].map(|i| through[i] - eye[i]);
    let t = dot(normal, gap) / facing;
    if t <= 0.0 {
        return None;
    }
    let at = [0, 1, 2].map(|i| eye[i] + toward[i] * t);
    Some(surface.nearest(Point2::new(at[0], at[1]), at[2]))
}

#[derive(Debug, Default)]
pub struct ModelLineTool {
    /// What to draw on. Without one, plans draw on their own level.
    pub plane: Option<WorkPlane>,
    pub pen: Pen,
    pub dashed: bool,
    /// A line style, which has its own say on dashes.
    pub style: Option<ElementId>,
    /// What it was begun on.
    begun: Option<WorkPlane>,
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
        self.pen.prompt()
    }

    pub fn snap(&self) -> Option<Snap> {
        self.snap
    }

    pub fn override_snap(&mut self, mode: SnapOverride) {
        self.override_next = Some(mode);
    }

    /// Takes the pointer to a place, if it is on the plane being drawn on.
    fn place(&mut self, at: Option<(WorkPlane, Point2)>) {
        self.at = at;
        let here = at.filter(|(plane, _)| self.begun.is_none_or(|b| b == *plane));
        self.pen.hover(here.map(|(_, at)| at));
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
        self.place(None);
        self.snap = None;
        let plane = self.plane_in_plan(level);
        if !doc.surface(&plane).is_ok_and(|s| s.is_flat()) {
            return;
        }
        if self.pen.picking {
            self.place(Some((plane, pointer.at)));
            let found = lines_on(doc, (None, level), walls, pointer, None);
            self.pen.offer(&found, pointer);
            return;
        }
        let pointer = Pointer {
            orthogonal: pointer.orthogonal && self.pen.shape() != Shape::Rectangle,
            ..pointer
        };
        let from = self.pen.from();
        let snap = find_snap_with(
            doc,
            level,
            walls,
            pointer,
            from,
            (self.override_next, self.pen.placed()),
        );
        self.snap = Some(snap);
        self.place(Some((plane, snap.point)));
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
            Some((plane, at)) => {
                let tangent = walls.iter().find_map(|w| tangent_at(w.location_line, at));
                self.add(doc, plane, at, (pointer.reach, tangent))
            }
            None => Err(Error::InvalidValue(
                "the work plane is upright, so draw on it in a section, an elevation or the viewer"
                    .into(),
            )),
        }
    }

    /// The pointer has moved over an upright view, to a place across and up.
    pub fn side_pointer(&mut self, doc: &Document, view: &Plane, at: Point2) {
        self.snap = None;
        self.place(place_in(doc, self.begun.or(self.plane), view, at).ok());
    }

    /// Says what there is to pick about a place on an upright view. Only those
    /// of the same number can follow each other.
    pub fn offer(
        &mut self,
        doc: &Document,
        view: &Plane,
        lines: &[(usize, Line2)],
        (at, reach): (Point2, f64),
    ) {
        if !self.pen.picking {
            return;
        }
        let on = |at| Some(place_in(doc, self.begun.or(self.plane), view, at).ok()?.1);
        let Some(at) = on(at) else {
            return;
        };
        // Seen from behind, what curves to the left does so to the right.
        let ends = [0.0, 1000.0].map(|x| on(Point2::new(x, 0.0)).map_or(0.0, |p| p.x));
        let along = ends[1] - ends[0];
        let carried = lines.iter().filter_map(|(of, line)| {
            let flat = Line2::new(on(line.start)?, on(line.end)?);
            match line.is_arc() {
                false => Some((*of, flat)),
                // At a slant it would be no arc.
                true if (along.abs() - 1000.0).abs() > 1e-3 => None,
                true => Some((
                    *of,
                    Line2 {
                        bulge: line.bulge * along.signum(),
                        ..flat
                    },
                )),
            }
        });
        let carried = carried.collect();
        self.pen.offer(&carried, pointer_at(at, reach));
    }

    pub fn side_click(
        &mut self,
        doc: &mut Document,
        view: &Plane,
        at: Point2,
        reach: f64,
    ) -> Result<Option<ElementId>> {
        let (plane, at) = place_in(doc, self.begun.or(self.plane), view, at)?;
        self.snap = None;
        self.add(doc, plane, at, (reach, None))
    }

    /// The plane a 3D view draws on: the one begun on or chosen, or else the
    /// lowest level.
    fn plane_in_space(&self, doc: &Document) -> Option<WorkPlane> {
        let lowest = doc.levels().first().map(|l| WorkPlane::Level(*l));
        self.begun.or(self.plane).or(lowest)
    }

    /// The pointer has moved over the 3D view, along a sight line.
    pub fn space_pointer(&mut self, doc: &Document, eye: [f64; 3], toward: [f64; 3]) {
        self.snap = None;
        let plane = self.plane_in_space(doc);
        let found = plane.and_then(|plane| {
            let at = meet(doc.surface(&plane).ok()?, eye, toward)?;
            Some((plane, at))
        });
        self.place(found);
    }

    /// A click in the 3D view, where its sight line meets the work plane.
    pub fn space_click(
        &mut self,
        doc: &mut Document,
        eye: [f64; 3],
        toward: [f64; 3],
        reach: f64,
    ) -> Result<Option<ElementId>> {
        let Some(plane) = self.plane_in_space(doc) else {
            return Err(Error::InvalidValue("there is no level to draw on".into()));
        };
        let Some(at) = meet(doc.surface(&plane)?, eye, toward) else {
            return Err(Error::InvalidValue(
                "that is not on the work plane, so turn the view to look at it".into(),
            ));
        };
        self.snap = None;
        self.add(doc, plane, at, (reach, None))
    }

    fn add(
        &mut self,
        doc: &mut Document,
        plane: WorkPlane,
        at: Point2,
        (reach, tangent): (f64, Option<(f64, f64)>),
    ) -> Result<Option<ElementId>> {
        self.begun = Some(plane);
        match self.pen.click(at, reach, tangent) {
            Some(lines) => self.draw(doc, plane, &lines).map(Some),
            None => {
                // Nothing was there to pick.
                self.begun = self.begun.filter(|_| self.pen.is_busy());
                Ok(None)
            }
        }
    }

    fn draw(&mut self, doc: &mut Document, plane: WorkPlane, lines: &[Line2]) -> Result<ElementId> {
        self.escape();
        let dashed = self.dashed;
        let style = self.style.filter(|s| doc.line_style(*s).is_ok());
        let (points, bulges) = run_of(lines);
        doc.transact("Model Line", |t| {
            let id = t.create_model_curve(plane, points, bulges, dashed && style.is_none())?;
            t.style_lines(&[id].into(), style)?;
            Ok(id)
        })
    }

    /// Enter: places a typed length, or else ends a chain of lines.
    pub fn finish(&mut self, doc: &mut Document) -> Result<Option<ElementId>> {
        match (self.begun, self.pen.enter()?) {
            (Some(plane), Some(lines)) => self.draw(doc, plane, &lines).map(Some),
            _ => Ok(None),
        }
    }

    fn surface(&self, doc: &Document) -> Option<Surface> {
        self.begun.and_then(|p| doc.surface(&p).ok())
    }

    /// What is being drawn, in plan and by elevation.
    pub fn preview(&self, doc: &Document) -> Vec<(Point2, f64)> {
        // One to pick shows before anything is begun.
        let plane = self.begun.or(self.at.map(|(plane, _)| plane));
        let Some(surface) = plane.and_then(|p| doc.surface(&p).ok()) else {
            return vec![];
        };
        let lines = self.pen.lines();
        let rest = lines.iter().flat_map(|l| l.points().into_iter().skip(1));
        let points = lines.first().map(|l| l.start).into_iter().chain(rest);
        points.map(|p| surface.locate(p)).collect()
    }

    /// The size of what is being drawn or has been typed for it, and where.
    pub fn readout(&self, doc: &Document) -> Option<((Point2, f64), String)> {
        let (at, size) = self.pen.readout()?;
        Some((self.surface(doc)?.locate(at), size))
    }

    /// Forgets what has been started. Returns false if nothing was.
    pub fn escape(&mut self) -> bool {
        self.begun = None;
        self.pen.escape()
    }
}
