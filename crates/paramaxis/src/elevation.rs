//! Elevation and section views: the model drawn flat by the GPU, with cut
//! faces, levels and grids drawn over it.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Instant;

use glam::{Vec2, Vec3};
use iced::widget::canvas::{self, Frame, Path};
use iced::widget::{shader, stack};
use iced::{Element, Event, Fill, Point, Rectangle, Renderer, Size, Theme, keyboard, mouse};
use paramaxis_core::{
    BuildingModel, Category, CategoryKind, CropFrame, DetailLevel, Document, Edge, EdgeLine,
    EdgeView, ElementId, Line2, Loop, PasteOn, Pens, Place, Point2, SectionStep, Side, Sight,
    Surface, VisualStyle,
};
use paramaxis_tools::{
    CurtainTool, CutFace, CutLayers, DimensionTool, DraftTool, Facing, LevelTool, LineTool,
    ModelLineTool, NoteTool, Plane, Pointer, SideBox, SideDrag, SideMove, Sketch, StructureTool,
    TextTool, can_tag, cut_faces, depths, extent, round_elevation, side_boxes, stepped_faces,
    stepped_layers,
};
use paramaxis_view::{FlatView, Projection, Ray, Scene};

use crate::callouts::{self, Callout};
use crate::cropping;
use crate::linework::{Found, Linework, LineworkTool, beside, closed, sides};
use crate::menu::Drag;
use crate::notes;
use crate::plan::{
    self, ACCENT, CUT_FILL, Choice, FAINT, INK, Mark, REACH, SHEET, Transform, dashed, label,
    stroke, tone,
};
use crate::tool::TagTool;
use crate::viewport;

/// How far the pointer must move to drag a level, in pixels.
pub const DRAG_THRESHOLD: f32 = 4.0;

/// Which view this is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    Facing(Facing),
    Section(ElementId),
    /// Straight at the work plane, for as long as it is wanted.
    WorkPlane,
}

impl Source {
    /// What drawings on it belong to. Nothing can be left on the work plane's.
    pub fn side(self) -> Option<Side> {
        match self {
            Self::Facing(facing) => Some(Side::Facing(facing)),
            Self::Section(id) => Some(Side::Section(id)),
            Self::WorkPlane => None,
        }
    }

    /// The view that shows a side, if it is not a 3D view.
    pub fn of(side: Side) -> Option<Self> {
        match side {
            Side::Facing(facing) => Some(Self::Facing(facing)),
            Side::Section(id) => Some(Self::Section(id)),
            _ => None,
        }
    }

    /// A number that no other view of the model has. The 3D view is 0.
    fn key(self) -> u64 {
        match self {
            Self::Facing(facing) => 1 + facing as u64,
            Self::WorkPlane => 8,
            Self::Section(id) => 16 + id.number(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    ViewChanged(Transform),
    Picked(Option<ElementId>, Choice),
    /// Everything that a box takes in.
    Boxed(Vec<ElementId>, Choice),
    /// The pin on something was clicked.
    Unpin(ElementId),
    LevelDragged(ElementId, f64),
    /// Part of a note or a cloud was dragged, which makes it this.
    NoteTo(ElementId, crate::notes::Reshaped),
    /// Shows the name of a level at its left (0) or right (1), or not.
    LevelBubble(ElementId, usize, bool),
    /// Puts it so far above the level, in millimetres on paper.
    LevelElbow(ElementId, usize, f64),
    /// Something was dragged, with all that is selected if it is too.
    Moved(ElementId, SideMove),
    /// The pointer's elevation, and how far 10 pixels is.
    Pointer(f64, f64),
    Clicked(f64, f64),
    /// The same while drawing, with a place across and up.
    Drawing(Point2, f64),
    Drew(Point2, f64),
    /// The same in a sketch, which does its own snapping.
    Sketching(Pointer),
    Sketched(Pointer, Choice),
    /// A right click on something, and where in the window.
    Menu(Option<ElementId>, Point),
    /// The outline of a callout was clicked.
    Callout(ElementId),
    /// It was right-clicked, at a place in the window.
    CalloutMenu(ElementId, Point),
    /// An edge of it, or all of it, is being dragged, in a view.
    CalloutTo(ElementId, [Point2; 2], Transform),
    /// It was let go.
    CalloutMoved,
    /// A double click on one, or on what refers to another view.
    Opened(ElementId),
    /// An edge of the frame is being dragged, in a view.
    CropTo(cropping::Cut, Transform),
    /// It was let go.
    Cropped,
}

/// A level or grid as it appears here.
struct Datum {
    id: ElementId,
    name: String,
    /// Elevation of a level, or distance across of a grid.
    at: f64,
    /// Whether the name of a level is at its left and right, and how far above
    /// it there, in millimetres on paper.
    bubbles: [bool; 2],
    elbows: [f64; 2],
}

/// Where the name of a level is on the screen, at one side of a view.
struct LevelName {
    shown: String,
    centre: Point,
    /// Where the line of the level gives way to the elbow, and that from there.
    elbow: Option<[Point; 4]>,
    /// The box that shows the name or not.
    tick: Point,
    half: f32,
}

/// A reference plane that is level or slopes, seen edge on.
#[derive(Debug, Clone)]
struct Slant {
    id: ElementId,
    name: String,
    /// Two places on it, from left to right.
    line: Line2,
}

impl Slant {
    /// As much of it as there is across a part of the view, and some more.
    fn within(&self, [low, high]: [Point2; 2]) -> Line2 {
        let middle = Point2::new((low.x + high.x) / 2.0, (low.y + high.y) / 2.0);
        let (on, (x, y)) = (self.nearest(middle), self.line.direction_at(0.0));
        let far = Line2::new(low, high).length();
        let at = |d: f64| Point2::new(on.x + x * d, on.y + y * d);
        Line2::new(at(-far), at(far))
    }

    /// The nearest place on it, which has no end.
    fn nearest(&self, at: Point2) -> Point2 {
        let (from, (x, y)) = (self.line.start, self.line.direction_at(0.0));
        let along = (at.x - from.x) * x + (at.y - from.y) * y;
        Point2::new(from.x + x * along, from.y + y * along)
    }

    fn gap(&self, at: Point2) -> f64 {
        Line2::new(self.nearest(at), at).length()
    }

    /// Whether it goes through a box.
    fn crosses(&self, [low, high]: [Point2; 2]) -> bool {
        let corners = [
            low,
            Point2::new(high.x, low.y),
            high,
            Point2::new(low.x, high.y),
        ];
        let sides = corners.map(|c| self.line.left_of(c) > 0.0);
        sides.iter().any(|s| *s != sides[0])
    }
}

impl LevelName {
    fn is_at(&self, at: Point) -> bool {
        (at.x - self.centre.x).abs() <= self.half && (at.y - self.centre.y).abs() <= 7.0
    }
}

/// What is written at the sides of a level.
#[derive(Clone, Copy)]
struct LevelNames<'a> {
    name: &'a str,
    bubbles: [bool; 2],
    elbows: [f64; 2],
}

impl Datum {
    fn names(&self) -> LevelNames<'_> {
        LevelNames {
            name: &self.name,
            bubbles: self.bubbles,
            elbows: self.elbows,
        }
    }
}

impl LevelNames<'_> {
    /// The name at a side of a view so wide, with the line at `y` for a height.
    fn at(&self, side: usize, at: f64, y: f32, width: f32) -> LevelName {
        let shown = format!("{}   {}", self.name, crate::properties::number(at, ""));
        let half = shown.chars().count() as f32 * 3.4 + 8.0;
        // One that is not there has not been moved aside either.
        let above = if self.bubbles[side] {
            self.elbows[side]
        } else {
            0.0
        };
        let up = y - above as f32 * plan::PER_PAPER;
        let from_side = |x: f32| if side == 0 { x } else { width - x };
        let corners = [
            (half * 2.0 + 30.0, y),
            (half * 2.0 + 24.0, y),
            (half * 2.0 + 6.0, up),
            (0.0, up),
        ];
        LevelName {
            shown,
            centre: Point::new(from_side(half), up - 10.0),
            elbow: (above != 0.0).then(|| corners.map(|(x, y)| Point::new(from_side(x), y))),
            tick: Point::new(from_side(half * 2.0 + 12.0), up - 10.0),
            half,
        }
    }
}

pub struct Elevation {
    /// How large it was when last drawn.
    pub seen: Cell<Size>,
    /// Detail lines on it and edges of regions, to snap to.
    drawn: Vec<Line2>,
    /// What clicks do not pick.
    pub skip: Arc<BTreeSet<ElementId>>,
    /// Whether dragging moves what was not selected before.
    pub drags: bool,
    style: VisualStyle,
    /// How many times smaller than life it is drawn on paper.
    pub scale: u32,
    /// What draws its lines.
    pens: Arc<Pens>,
    detail: DetailLevel,
    sun: Option<paramaxis_view::Sunlight>,
    source: Source,
    plane: Plane,
    /// How far beyond the plane the view starts, and how far it then sees.
    range: (f64, f64),
    /// The parts of a section.
    steps: Vec<SectionStep>,
    /// Left and right limits of a section.
    crop: Option<(f64, f64)>,
    /// Opposite corners of the only part to show, if it is cut off.
    pub frame: Option<[Point2; 2]>,
    /// Those of its marks that stand for other views.
    referring: BTreeSet<ElementId>,
    /// What is held where it is.
    pinned: BTreeSet<ElementId>,
    /// Whether the edges of that are left out.
    pub hides_frame: bool,
    /// The outline inside the frame, if it is not simply a rectangle.
    pub shape: Option<Loop>,
    /// Which parts of it other views enlarge, and the one that was clicked.
    pub callouts: Vec<Callout>,
    pub chosen: Option<ElementId>,
    extent: Option<[(f64, f64); 2]>,
    faces: Vec<CutFace>,
    /// What some of those are outlined in, if not in black.
    inks: BTreeMap<ElementId, plan::Ink>,
    /// Edges that are drawn in a way of their own.
    linework: Linework,
    /// What those are made of, if it is detailed enough to show that.
    layers: CutLayers,
    patterns: paramaxis_core::Patterns,
    levels: Vec<Datum>,
    grids: Vec<Datum>,
    planes: Vec<Datum>,
    slants: Vec<Slant>,
    view: Option<Transform>,
    /// Whether it is only to draw on, and shows nothing of the building.
    blank: bool,
    /// What is drawn on it.
    marks: Vec<(ElementId, Mark)>,
    /// Places that drawing snaps to, across and up.
    corners: Vec<Point2>,
    /// What the work plane's own view looks at.
    pub surface: Option<Surface>,
    /// What lines are drawn on, if that is to be seen.
    pub work: Option<crate::work_plane::Shown>,
}

/// What drawing on it would do.
pub enum Draws<'a> {
    Draft(&'a DraftTool),
    Dimension(&'a Document, &'a DimensionTool),
    Tag(&'a Document, &'a TagTool),
    Note(&'a Document, &'a NoteTool),
    Paste(&'a crate::pasting::Pasting),
    Modify(&'a Document, &'a paramaxis_tools::ModifyTool),
    /// Something to go along a wall.
    Trim(&'a StructureTool),
    Line(&'a Document, &'a ModelLineTool),
    /// A reference plane.
    Plane(&'a LineTool),
    Text(&'a TextTool),
    Sketch(&'a Sketch),
    /// Changes what is there, so it goes by the place itself and not by what
    /// is near it.
    Edges(&'a LineworkTool),
    /// Changes the grid of a curtain wall.
    Curtain(&'a CurtainTool),
}

/// The part of a line between two places across, if any of it is. A curve that
/// goes past them is left out.
fn within(line: Line2, low: f64, high: f64) -> Option<Line2> {
    let is_in = |q: &Point2| q.x >= low - 0.01 && q.x <= high + 0.01;
    if is_in(&line.start) && is_in(&line.end) {
        return Some(line);
    }
    let (a, b) = (line.start, line.end);
    if line.is_arc() || (b.x - a.x).abs() < 0.01 {
        return None;
    }
    let cut = |q: Point2| {
        let x = q.x.clamp(low, high);
        Point2::new(x, a.y + (b.y - a.y) * (x - a.x) / (b.x - a.x))
    };
    Some(Line2::new(cut(a), cut(b)))
        .filter(|l| is_in(&l.start) && is_in(&l.end) && l.length() > 1.0)
}

impl Elevation {
    /// How some things that are drawn on it look.
    pub fn marks_of(&self, ids: &BTreeSet<ElementId>) -> impl Iterator<Item = (ElementId, &Mark)> {
        let marks = self.marks.iter().filter(|(id, _)| ids.contains(id));
        marks.map(|(id, mark)| (*id, mark))
    }

    /// `None` if the section it is for no longer exists.
    pub fn new(
        doc: &Document,
        model: &BuildingModel,
        source: Source,
        surface: Option<Surface>,
    ) -> Option<Self> {
        let mut elevation = Self {
            seen: Cell::new(UNSEEN),
            drawn: vec![],
            skip: Arc::default(),
            drags: false,
            style: VisualStyle::default(),
            scale: 100,
            pens: Arc::default(),
            detail: DetailLevel::Fine,
            sun: None,
            source,
            plane: Plane::facing(Facing::South),
            range: (0.0, 1.0),
            steps: vec![],
            crop: None,
            frame: None,
            referring: BTreeSet::new(),
            pinned: BTreeSet::new(),
            hides_frame: false,
            shape: None,
            callouts: vec![],
            chosen: None,
            extent: None,
            faces: vec![],
            inks: BTreeMap::new(),
            linework: Linework::default(),
            layers: CutLayers::default(),
            patterns: Default::default(),
            levels: vec![],
            grids: vec![],
            planes: vec![],
            slants: vec![],
            view: None,
            blank: false,
            marks: vec![],
            corners: vec![],
            surface,
            work: None,
        };
        elevation.refresh(doc, model).then_some(elevation)
    }

    /// Whether it has a thing in it by name, has it drawn on it or cuts it.
    pub fn names(&self, id: ElementId) -> bool {
        let upright = self.grids.iter().chain(&self.planes);
        let mut upright = upright.filter(|d| self.reaches(d.at));
        let mut levels = self.levels.iter().filter(|d| self.rises_to(d.at));
        levels.any(|d| d.id == id)
            || upright.any(|d| d.id == id)
            || self.slants.iter().any(|s| s.id == id)
            || self.marks.iter().any(|(mark, _)| *mark == id)
            || self.faces.iter().any(|f| f.id == id && self.frames(f))
    }

    /// Whether any of what is cut is in the frame, and between the ends of a
    /// section.
    fn frames(&self, face: &CutFace) -> bool {
        let within = self.crop.is_none_or(|(a, b)| {
            let all = || face.outline.iter();
            all().any(|(x, _)| *x >= a) && all().any(|(x, _)| *x <= b)
        });
        within
            && self.frame.is_none_or(|[low, high]| {
                let all = || face.outline.iter();
                all().any(|(x, _)| *x >= low.x)
                    && all().any(|(x, _)| *x <= high.x)
                    && all().any(|(_, z)| *z >= low.y)
                    && all().any(|(_, z)| *z <= high.y)
            })
    }

    /// Whether the frame takes in something that far across.
    fn reaches(&self, x: f64) -> bool {
        self.frame.is_none_or(|[a, b]| x >= a.x && x <= b.x)
    }

    /// Whether it takes in a height.
    fn rises_to(&self, z: f64) -> bool {
        self.frame.is_none_or(|[a, b]| z >= a.y && z <= b.y)
    }

    /// Whether a place is neither beyond the ends of a section nor cut off.
    pub fn keeps(&self, at: Point2) -> bool {
        let within = self.crop.is_none_or(|(a, b)| at.x >= a && at.x <= b);
        let shape = self.shape.as_ref();
        let inside = shape.is_none_or(|s| paramaxis_core::is_inside(s, at));
        within && inside && self.reaches(at.x) && self.rises_to(at.y)
    }

    /// Whether it is cut where its plane is, and not from outside.
    pub fn is_cut(&self) -> bool {
        self.crop.is_some()
    }

    /// A frame round all there is, with its levels.
    pub fn round(&self) -> CropFrame {
        let [mut low, mut high] = self.built();
        for level in &self.levels {
            low.y = low.y.min(level.at - 500.0);
            high.y = high.y.max(level.at + 500.0);
        }
        if let Some((left, right)) = self.crop {
            (low.x, high.x) = (left, right.max(left + CropFrame::LEAST_FLAT));
        }
        CropFrame {
            low: [low.x, low.y],
            high: [high.x, high.y],
            off: false,
            unseen: false,
        }
    }

    /// Has the sun shine from elsewhere, if there are shadows.
    pub fn face_sun(&mut self, towards: glam::Vec3) {
        if let Some(sun) = &mut self.sun {
            sun.direction = towards;
        }
    }

    fn sight(&self) -> Sight {
        Sight::along(self.detail, self.plane.forward())
    }

    /// Follows the document. Returns false if there is nothing left to show.
    pub fn refresh(&mut self, doc: &Document, model: &BuildingModel) -> bool {
        // Where it is seen from while it is empty, or fits all that is on it.
        let before = (self.blank && self.view.is_none()).then(|| {
            let size = self.seen.get();
            (self.transform(size), size, self.marks.len(), self.scale)
        });
        let upright = doc.upright(self.side());
        self.style = upright.visual_style();
        self.detail = upright.detail_level();
        self.scale = self.side().map_or(100, |side| doc.side_scale(side));
        let corner = |[x, y]: [f64; 2]| Point2::new(x, y);
        let crop = upright.cropped_to();
        self.frame = crop.map(|c| [corner(c.low), corner(c.high)]);
        self.hides_frame = crop.is_some_and(|c| c.unseen);
        self.shape = upright.cropped_shape().cloned();
        // Its ground is seen edge on.
        self.sun = crate::sun::light_of(doc, &doc.sun(), &upright, None);
        // A callout shows what the view it is of does.
        let whole = self.side().map(|side| doc.whole_side(side));
        match whole.and_then(Source::of).unwrap_or(self.source) {
            Source::Facing(facing) => {
                self.plane = Plane::facing(facing);
                let (near, far) = depths(model, &self.plane).unwrap_or((0.0, 0.0));
                self.range = (near - 1000.0, far - near + 2000.0);
                self.extent = extent(model, &self.plane);
            }
            Source::Section(id) => {
                let Ok((line, depth)) = doc.section_cut(id) else {
                    return false;
                };
                self.plane = Plane::section(line);
                self.steps = doc.section_steps(id).unwrap_or_default();
                let nearest = self.steps.iter().map(|s| s.beyond).fold(f64::MAX, f64::min);
                self.range = (nearest, depth - nearest);
                self.crop = Some((0.0, line.length()));
                self.extent = extent(model, &self.plane).map(|[_, heights]| {
                    // What lies outside the line is not shown.
                    [(0.0, line.length()), heights]
                });
                self.faces = stepped_faces(model, &self.plane, &self.steps, self.sight());
            }
            Source::WorkPlane => {
                let Some(Surface::Upright(line)) = self.surface else {
                    return false;
                };
                let seen = Plane::section(line);
                let range = depths(model, &seen);
                let back = range.is_some_and(|(near, far)| far < 1.0 && near < -1.0);
                // From the other side, if there is nothing on this one.
                self.plane = match back {
                    true => Plane::section(Line2::new(line.end, line.start)),
                    false => seen,
                };
                let far = range.map_or(1000.0, |(near, far)| if back { -near } else { far });
                self.range = (0.0, far.max(0.0) + 1000.0);
                self.extent = extent(model, &self.plane);
                self.faces = cut_faces(model, &self.plane, self.sight());
            }
        }
        let callouts = self.side().map(|side| callouts::on_side(doc, side));
        self.callouts = callouts.unwrap_or_default();
        self.linework = match self.side() {
            Some(side) => Linework::new(doc, model, EdgeView::Upright(Some(side)), self.scale),
            None => Linework::default(),
        };
        self.inks.clear();
        // Those that suit the size that writing is shown at.
        let pens = Arc::new(doc.pens(self.scale));
        self.pens = pens.clone();
        if doc.paints(&upright)
            && !self.faces.is_empty()
            && let Ok(look) = doc.upright_look(&upright, model)
        {
            let ids = self.faces.iter().map(|f| f.id);
            let ink = |id| {
                let ink = plan::Ink::new(look.of(id)?, &pens, CategoryKind::Model);
                Some((id, ink.cutting()))
            };
            self.inks = ids.filter_map(ink).collect();
        }
        self.patterns = doc.patterns();
        self.layers = match self.detail >= DetailLevel::Medium && !self.faces.is_empty() {
            true => stepped_layers(model, &self.plane, &self.steps),
            false => CutLayers::default(),
        };
        let levels = doc.levels().into_iter().map(|id| Datum {
            id,
            name: doc.name(id).unwrap_or_default().into(),
            at: doc.elevation(id).unwrap_or_default(),
            bubbles: doc.level_bubbles(id).unwrap_or_default(),
            elbows: doc.level_elbows(id).unwrap_or_default(),
        });
        self.levels = levels.collect();
        let (fx, fy) = self.plane.forward();
        let end_on = |(id, line): (ElementId, Line2)| {
            // Only those seen end on are a single line here.
            let (dx, dy) = (line.end.x - line.start.x, line.end.y - line.start.y);
            let along = (dx * fx + dy * fy).abs() / line.length();
            (along > 0.9999).then(|| Datum {
                id,
                name: doc.name(id).unwrap_or_default().into(),
                at: self.plane.across(line.start),
                bubbles: [false; 2],
                elbows: [0.0; 2],
            })
        };
        self.grids = doc
            .straight_grids()
            .into_iter()
            .filter_map(end_on)
            .collect();
        let planes = doc.reference_planes().into_iter();
        self.planes = planes.filter_map(end_on).collect();
        let built = self.built();
        let slants = doc.sloping_planes().into_iter();
        let slants = slants.filter_map(|(id, line, [from, to])| {
            let name = doc.name(id).unwrap_or_default().into();
            if from == to {
                // Edge on from every side.
                let ends = built.map(|p| Point2::new(p.x, from));
                let line = Line2::new(ends[0], ends[1]);
                return Some(Slant { id, name, line });
            }
            let (x, y) = line.direction_at(0.0);
            if (x * fx + y * fy).abs() > 1e-4 {
                return None;
            }
            let a = Point2::new(self.plane.across(line.start), from);
            let b = Point2::new(self.plane.across(line.end), to);
            let line = if a.x < b.x {
                Line2::new(a, b)
            } else {
                Line2::new(b, a)
            };
            Some(Slant { id, name, line })
        });
        self.slants = slants.collect();
        let marks = self
            .side()
            .map(|side| doc.written_on(side, self.scale.into(), model));
        let marks = marks.into_iter().flatten();
        let marks = marks.map(|(id, written)| (id, Mark::new(doc, written)));
        self.marks = marks.collect();
        let refers = |id: &ElementId| {
            let draft = doc.draft(*id);
            matches!(
                draft,
                Some(paramaxis_core::Draft::Reference { to: Some(_), .. })
            )
        };
        let referring = self.marks.iter().map(|(id, _)| *id);
        self.referring = referring.filter(refers).collect();
        self.pinned = doc.held_back(false, true);
        if doc.paints(&upright)
            && let Ok(look) = doc.upright_look(&upright, model)
        {
            let inks = self.marks.iter().filter_map(|(id, mark)| {
                let look = look.of(*id)?;
                let kind = mark.category().kind();
                Some((*id, plan::Ink::new(look, &pens, kind)))
            });
            self.inks.extend(inks);
        }
        self.corners = self
            .faces
            .iter()
            .flat_map(|f| &f.outline)
            .map(|(x, z)| Point2::new(*x, *z))
            .collect();
        let drawn = self.side().map(|side| doc.detail_lines_at(side));
        let drawn = drawn.into_iter().flatten().map(|(_, line)| line);
        self.drawn = drawn.collect();
        let ends = self.drawn.iter().flat_map(|l| [l.start, l.end]);
        self.corners.extend(ends);
        let edges = model.walls().values().flat_map(|w| {
            let g = &w.geometry;
            let ends = [g.exterior_face, g.interior_face].map(|f| [f.start, f.end]);
            let heights = [g.base_elevation, g.top_elevation];
            let ends: Vec<_> = ends.into_iter().flatten().map(|p| (p, heights)).collect();
            let openings = w.openings().iter().flat_map(|o| {
                let sides = [o.from, o.to].map(|x| g.centerline.at(x));
                sides.map(|p| (p, [o.bottom, o.top]))
            });
            ends.into_iter().chain(openings).collect::<Vec<_>>()
        });
        let edges = edges.flat_map(|(p, heights)| {
            let x = self.plane.across(p);
            heights.map(|z| Point2::new(x, z))
        });
        let edges: Vec<_> = edges.collect();
        self.corners.extend(edges);
        let lines = doc.model_lines().map(|(id, _)| id);
        let lines = lines.filter_map(|id| doc.model_line_points(id).ok());
        let ends = lines
            .flatten()
            .map(|(p, z)| Point2::new(self.plane.across(p), z));
        let ends: Vec<_> = ends.collect();
        self.corners.extend(ends);
        self.blank = matches!(self.source, Source::Section(id) if doc.is_drafting_view(id));
        if self.blank {
            self.leave_blank(before);
        }
        true
    }

    /// Leaves only what is drawn on it.
    fn leave_blank(&mut self, before: Option<(Transform, Size, usize, u32)>) {
        (self.levels, self.grids, self.planes) = (vec![], vec![], vec![]);
        self.slants.clear();
        self.crop = None;
        let ends = self.drawn.iter().flat_map(|l| [l.start, l.end]);
        self.corners = ends.collect();
        let paper = f64::from(self.scale);
        let boxes = self.marks.iter().filter_map(|(_, mark)| match mark {
            Mark::Note(shape) => Some(notes::extent(shape, paper)),
            mark => mark_box(mark),
        });
        let drawn = boxes.reduce(|[a, b], [p, q]| {
            [
                Point2::new(a.x.min(p.x), a.y.min(p.y)),
                Point2::new(b.x.max(q.x), b.y.max(q.y)),
            ]
        });
        // It stays still while it is drawn on, rather than fitting each line.
        if let (Some((seen, size, count, scale)), Some([low, high])) = (before, drawn)
            && count < self.marks.len()
            && size != UNSEEN
            && scale == self.scale
        {
            let corners = [Point::ORIGIN, Point::new(size.width, size.height)];
            let [a, b] = corners.map(|q| seen.to_model(q, size));
            if low.x >= a.x && high.x <= b.x && low.y >= b.y && high.y <= a.y {
                self.view = Some(seen);
            }
        }
        // With nothing on it, so much of a sheet.
        let [low, high] =
            drawn.unwrap_or_else(|| BLANK.map(|[x, y]| Point2::new(x * paper, y * paper)));
        self.extent = Some([(low.x, high.x), (low.y, high.y)]);
    }

    pub fn side(&self) -> Option<Side> {
        self.source.side()
    }

    /// Whether it is a drafting view, which shows nothing of the building.
    pub fn is_blank(&self) -> bool {
        self.blank
    }

    pub fn plane(&self) -> &Plane {
        &self.plane
    }

    /// Opposite corners of what there is to see, with a little room round it.
    pub fn built(&self) -> [Point2; 2] {
        let [(left, right), (low, high)] = self.extent.unwrap_or([(0.0, 10_000.0), (0.0, 3000.0)]);
        let room = match self.blank {
            true => f64::from(self.scale) * 5.0,
            false => 500.0,
        };
        [
            Point2::new(left - room, low - room),
            Point2::new(right + room, high + room),
        ]
    }

    /// How far beyond it the walls begin and end, with some room, for what goes
    /// through the whole building.
    pub fn through(&self, model: &BuildingModel) -> (f64, f64) {
        let walls = model.walls().values().flat_map(|w| w.outline());
        let far = walls.map(|p| self.plane.beyond(p));
        let (near, far) = far.fold((f64::MAX, f64::MIN), |(a, b), d| (a.min(d), b.max(d)));
        match near < far {
            true => (near - 1500.0, far + 1500.0),
            false => (0.0, 10_000.0),
        }
    }

    /// The nearest corner to a place, or else the level or grid it is on.
    fn snapped(&self, at: Point2, reach: f64) -> Point2 {
        let gap = |p: &Point2| Line2::new(*p, at).length();
        let corner = self.corners.iter().min_by(|a, b| gap(a).total_cmp(&gap(b)));
        if let Some(corner) = corner.filter(|p| gap(p) <= reach) {
            return *corner;
        }
        let onto = |data: &[Datum], v: f64| {
            let near = data.iter().map(|d| d.at).filter(|d| (d - v).abs() <= reach);
            near.min_by(|a, b| (a - v).abs().total_cmp(&(b - v).abs()))
                .unwrap_or(v)
        };
        // Where nothing else is in reach, a reference plane.
        let x = onto(&self.grids, at.x);
        let x = if x == at.x { onto(&self.planes, x) } else { x };
        let near = Point2::new(x, onto(&self.levels, at.y));
        if near != at {
            return near;
        }
        let slants = self.slants.iter().map(|s| s.nearest(at));
        let slant = slants.min_by(|a, b| gap(a).total_cmp(&gap(b)));
        slant.filter(|p| gap(p) <= reach).unwrap_or(at)
    }

    /// What a sketch on it snaps to: places, and lines right across it.
    pub fn guides(&self) -> (&[Point2], Vec<Line2>) {
        let [low, high] = self.built();
        let upright = self.grids.iter().chain(&self.planes);
        let upright =
            upright.map(|d| Line2::new(Point2::new(d.at, low.y), Point2::new(d.at, high.y)));
        let level = self.levels.iter();
        let level = level.map(|d| Line2::new(Point2::new(low.x, d.at), Point2::new(high.x, d.at)));
        let drawn = self.drawn.iter().copied();
        let slants = self.slants.iter().map(|s| s.within([low, high]));
        let all = upright.chain(level).chain(slants).chain(drawn);
        (&self.corners, all.collect())
    }

    /// The outline of where a face is cut, in the model.
    fn cut_outline(&self, face: &CutFace) -> Vec<Place> {
        let corners = face.outline.iter().chain(face.outline.first());
        let place = |(x, z): &(f64, f64)| {
            let at = self.plane.point(*x, face.beyond);
            [at.x, at.y, *z]
        };
        corners.map(place).collect()
    }

    /// The edge under the pointer that is not drawn as `line` already, with
    /// what it is part of.
    pub fn edge_at(&self, scene: &Scene, at: Point2, reach: f64, line: EdgeLine) -> Option<Found> {
        if !self.keeps(at) {
            return None;
        }
        // What is cut is in front of everything else.
        let outline = |f: &CutFace| -> Vec<_> {
            let corners = f.outline.iter().map(|(x, z)| Point2::new(*x, *z));
            closed(&corners.collect::<Vec<_>>())
        };
        let seen = |l: &Line2| {
            let is_cut = |q: &Point2| self.faces.iter().any(|f| f.contains(q.x, q.y));
            !beside(*l, at).iter().all(is_cut)
        };
        let faces = self.faces.iter().flat_map(|f| {
            let lines = sides(&outline(f)).into_iter().filter(seen);
            lines.map(move |l| (f, l))
        });
        let place = |f: &CutFace, p: Point2| {
            let on = self.plane.point(p.x, f.beyond);
            [on.x, on.y, p.y]
        };
        let near = faces.filter_map(|(f, l)| {
            let id = f.id;
            let gap = Line2::new(l.nearest(at), at).length();
            let ends = [place(f, l.start), place(f, l.end)];
            (gap <= reach && !self.linework.is_drawn(id, &ends, line)).then_some((gap, id, ends))
        });
        if let Some((_, id, ends)) = near.min_by(|a, b| a.0.total_cmp(&b.0)) {
            let own = self.faces.iter().filter(|f| f.id == id);
            let own = own.flat_map(|f| {
                let sides = sides(&outline(f)).into_iter();
                sides.map(move |l| [place(f, l.start), place(f, l.end)])
            });
            let all: Vec<_> = own.collect();
            let from = all.iter().position(|e| *e == ends)?;
            return Some((id, paramaxis_core::whole_edge(&all, from)));
        }
        let (fx, fy) = self.plane.forward();
        let ray = Ray {
            origin: scene.locate(self.plane.point(at.x, self.starts_at(at.x)), at.y),
            direction: Vec3::new(fx as f32, fy as f32, 0.0),
            reach: ((self.range.0 + self.range.1 - self.starts_at(at.x)) / 1000.0) as f32,
            slack: ((reach / 1000.0) as f32, 0.0),
        };
        let shown = (scene, self.style == VisualStyle::Wireframe);
        scene.edge_at(ray, self.sight(), shown, &self.linework.edges, line)
    }

    /// Straight lines near a place: levels, grids and the like, what is drawn
    /// on it, and the edge of what is seen there.
    pub fn lines_near(&self, scene: &Scene, at: Point2, reach: f64) -> Vec<Line2> {
        let mut found = self.guides().1;
        found.extend(self.edges_near(scene, at, reach));
        found
    }

    /// The parts of the edge that is seen at a place, if it is straight.
    fn edges_near(&self, scene: &Scene, at: Point2, reach: f64) -> Vec<Line2> {
        // Any that is not hidden.
        let edge = self.edge_at(scene, at, reach, EdgeLine::Invisible);
        let [from, to] = [0.0, 1.0].map(|x| self.plane.point(x, 0.0));
        let right = (to.x - from.x, to.y - from.y);
        let place = |q: &Place| {
            let along = (q[0] - from.x) * right.0 + (q[1] - from.y) * right.1;
            Point2::new(along, q[2])
        };
        let sides = edge.iter().flat_map(|(_, sides)| sides);
        let sides = sides.map(|[a, b]| Line2::new(place(a), place(b)));
        let sides: Vec<_> = sides.filter(|l| l.length() > 1e-3).collect();
        // Those of something round are no line to speak of.
        let way = sides.first().map(|l| l.direction_at(0.0));
        let is_straight = sides.iter().all(|l| {
            let ((x, y), (u, v)) = (l.direction_at(0.0), way.unwrap_or_default());
            (x * v - y * u).abs() < 1e-3
        });
        if is_straight { sides } else { vec![] }
    }

    /// What can be drawn along near a place. Only those of the same number can
    /// follow each other: lines drawn on it, and the outline of each thing cut.
    pub fn pickable(&self, scene: &Scene, at: Point2, reach: f64) -> Vec<(usize, Line2)> {
        if !self.keeps(at) {
            return vec![];
        }
        let drawn = self.drawn.iter().map(|l| (0, *l));
        let datums = self.guides().1.into_iter();
        let datums = datums.filter(|l| !self.drawn.contains(l)).map(|l| (1, l));
        let cut = self.faces.iter().enumerate().flat_map(|(i, f)| {
            let corners = f.outline.iter().map(|(x, z)| Point2::new(*x, *z));
            let around = sides(&closed(&corners.collect::<Vec<_>>()));
            around.into_iter().map(move |l| (3 + i, l))
        });
        let mut found: Vec<_> = drawn.chain(datums).chain(cut).collect();
        // However many parts an edge is seen in, it is one.
        let seen = self.edges_near(scene, at, reach);
        if let Some(first) = seen.first() {
            let (x, y) = first.direction_at(0.0);
            let along = |q: &Point2| q.x * x + q.y * y;
            let ends = || seen.iter().flat_map(|l| [l.start, l.end]);
            let start = ends().min_by(|a, b| along(a).total_cmp(&along(b)));
            let end = ends().max_by(|a, b| along(a).total_cmp(&along(b)));
            found.extend(start.zip(end).map(|(a, b)| (2, Line2::new(a, b))));
        }
        // A section shows nothing past its ends.
        if let Some((low, high)) = self.crop {
            found = found
                .into_iter()
                .filter_map(|(of, l)| Some((of, within(l, low, high)?)))
                .collect();
        }
        found
    }

    /// The wall seen at a place, and whether that is its interior.
    pub fn wall_at(
        &self,
        scene: &Scene,
        model: &BuildingModel,
        at: Point2,
    ) -> Option<(ElementId, bool)> {
        self.wall_at_but(scene, model, at, &self.skip)
    }

    /// The nearest wall at a place that is one of some kind, looking past
    /// others in front, such as the end of a wall that meets it.
    pub fn wall_of_kind_at(
        &self,
        scene: &Scene,
        model: &BuildingModel,
        at: Point2,
        is_kind: impl Fn(ElementId) -> bool,
    ) -> Option<ElementId> {
        let mut skip = (*self.skip).clone();
        for _ in 0..4 {
            let Some((id, _)) = self.wall_at_but(scene, model, at, &skip) else {
                break;
            };
            if is_kind(id) {
                return Some(id);
            }
            skip.insert(id);
        }
        // Where another stands in front of all of it, as at a corner, by where
        // it is.
        let boxes = side_boxes(model, &self.plane).into_iter();
        let mut found = boxes.filter(|(id, [p, q])| {
            let is_in = (p.x..=q.x).contains(&at.x) && (p.y..=q.y).contains(&at.y);
            is_in && !self.skip.contains(id) && model.walls().contains_key(id) && is_kind(*id)
        });
        found.next().map(|(id, _)| id)
    }

    fn wall_at_but(
        &self,
        scene: &Scene,
        model: &BuildingModel,
        at: Point2,
        skip: &BTreeSet<ElementId>,
    ) -> Option<(ElementId, bool)> {
        if !self.keeps(at) {
            return None;
        }
        let (fx, fy) = self.plane.forward();
        let ray = Ray {
            origin: scene.locate(self.plane.point(at.x, self.starts_at(at.x)), at.y),
            direction: Vec3::new(fx as f32, fy as f32, 0.0),
            reach: ((self.range.0 + self.range.1 - self.starts_at(at.x)) / 1000.0) as f32,
            slack: (0.0, 0.0),
        };
        let id = scene.pick_but(ray, self.sight(), skip)?;
        let g = model.walls().get(&id)?.geometry;
        let (a, b) = (g.interior_face.start, g.exterior_face.start);
        Some((id, (b.x - a.x) * fx + (b.y - a.y) * fy > 0.0))
    }

    /// The nearest thing built at a place, hidden things aside.
    pub fn built_at(&self, scene: &Scene, at: Point2) -> Option<ElementId> {
        if !self.keeps(at) || !self.reaches(at.x) || !self.rises_to(at.y) {
            return None;
        }
        let mut faces = self.faces.iter().rev();
        let cut = faces.find(|f| f.contains(at.x, at.y) && !self.skip.contains(&f.id));
        if let Some(cut) = cut {
            return Some(cut.id);
        }
        let (fx, fy) = self.plane.forward();
        let ray = Ray {
            origin: scene.locate(self.plane.point(at.x, self.starts_at(at.x)), at.y),
            direction: Vec3::new(fx as f32, fy as f32, 0.0),
            reach: ((self.range.0 + self.range.1 - self.starts_at(at.x)) / 1000.0) as f32,
            slack: (0.0, 0.0),
        };
        scene.pick_but(ray, self.sight(), &self.skip)
    }

    /// What a dimension could measure to about a place: levels, grids and
    /// planes, and whatever is built there.
    pub fn measured_at(&self, scene: &Scene, at: Point2, reach: f64) -> Vec<ElementId> {
        let levels = self.levels.iter().filter(|l| self.rises_to(l.at));
        let data = levels.chain(&self.grids).chain(&self.planes);
        let data = data.map(|d| d.id).chain(self.slants.iter().map(|s| s.id));
        let mut found: Vec<_> = data.filter(|id| !self.skip.contains(id)).collect();
        // An edge can be pointed at from just outside it too.
        let off = [0.0, reach * 0.7, -reach * 0.7];
        for (dx, dz) in off.iter().flat_map(|x| off.map(|z| (*x, z))) {
            let id = self.built_at(scene, Point2::new(at.x + dx, at.y + dz));
            if let Some(id) = id.filter(|id| !found.contains(id)) {
                found.push(id);
            }
        }
        found
    }

    /// Tells what is being drawn which edge is at a place, if it is about those.
    /// A height is of that, or else of the place itself. Returns where that is.
    pub fn aim(
        &self,
        (doc, model): (&Document, &BuildingModel),
        scene: &Scene,
        tool: &mut DraftTool,
        (at, reach): (Point2, f64),
    ) -> Point2 {
        if !tool.wants_edge() {
            return at;
        }
        let Some(side) = self.side() else {
            return at;
        };
        let ids = self.measured_at(scene, at, reach);
        let is_height = tool.kind == paramaxis_tools::DraftKind::Spot;
        if is_height {
            let near = doc.heights_near(side, &ids, (at, reach), model);
            tool.height = near.first().copied();
        }
        let near = match tool.height {
            Some(_) => vec![],
            None => doc.edges_near(side, &ids, (at, reach), model),
        };
        tool.offer_edges(&near);
        match is_height && tool.height.is_none() && tool.picked_edges().next().is_none() {
            true => self.snapped(at, reach),
            false => at,
        }
    }

    /// What a tag would be about at a place, and where the tag would go.
    pub fn taggable(
        &self,
        (doc, model): (&Document, &BuildingModel),
        scene: &Scene,
        at: Point2,
    ) -> Option<(Side, ElementId, Point2)> {
        let side = self.side()?;
        let id = self.built_at(scene, at)?;
        let category = doc.category(id).ok().filter(|c| can_tag(*c))?;
        let is_opening = matches!(category, Category::Doors | Category::Windows);
        let middle = is_opening
            .then(|| doc.side_anchor(side, id, model))
            .flatten();
        Some((side, id, middle.unwrap_or(at)))
    }

    /// The room at a place that a section goes through.
    pub fn room_at(
        &self,
        (doc, model): (&Document, &BuildingModel),
        at: Point2,
    ) -> Option<(Side, ElementId, Point2)> {
        let side = self.side().filter(|_| self.keeps(at))?;
        let within =
            |[a, b]: &[Point2; 2]| at.x >= a.x && at.x <= b.x && at.y >= a.y && at.y <= b.y;
        let mut rooms = doc.rooms_cut(side, model).into_iter();
        let (id, _) = rooms.find(|(_, parts)| parts.iter().any(within))?;
        Some((side, id, at))
    }

    /// What a tag would be about: a room, or else something built.
    pub fn tagged_at(
        &self,
        of: (&Document, &BuildingModel),
        scene: &Scene,
        at: Point2,
        rooms: bool,
    ) -> Option<(Side, ElementId, Point2)> {
        match rooms {
            true => self.room_at(of, at),
            false => self.taggable(of, scene, at),
        }
    }

    /// All that can be seen and that a tag here could be about, each with where
    /// that would go.
    pub fn taggables(
        &self,
        (doc, model): (&Document, &BuildingModel),
        scene: &Scene,
    ) -> Vec<(ElementId, Point2)> {
        let boxes = model.seen_boxes(|p| self.plane.across(p), None);
        let seen = boxes.into_iter().filter_map(|(id, [a, b])| {
            let category = doc.category(id).ok().filter(|c| can_tag(*c))?;
            let part = |x: f64, z: f64| Point2::new(a.x + (b.x - a.x) * x, a.y + (b.y - a.y) * z);
            let is_opening = matches!(category, Category::Doors | Category::Windows);
            // One that is seen edge on has nowhere for a tag.
            let least = if is_opening { 400.0 } else { 20.0 };
            if b.x - a.x <= least {
                return None;
            }
            let mut places = [(0.5, 0.5), (0.25, 0.3), (0.75, 0.7)].into_iter();
            let seen = places.find(|(x, z)| self.built_at(scene, part(*x, *z)) == Some(id))?;
            let middle = part(0.5, 0.5);
            Some((
                id,
                if is_opening {
                    middle
                } else {
                    part(seen.0, seen.1)
                },
            ))
        });
        seen.collect()
    }

    /// How it is looked at, unless it shows everything by itself.
    pub fn looked_at(&self) -> Option<Transform> {
        self.view
    }

    pub fn set_view(&mut self, view: Option<Transform>) {
        self.view = view;
    }

    pub fn transform(&self, size: Size) -> Transform {
        self.seen.set(size);
        self.view.unwrap_or_else(|| {
            if let Some([low, high]) = self.frame {
                let margin = (high.x - low.x) * 0.1;
                let corners = [
                    Point2::new(low.x - margin, low.y),
                    Point2::new(high.x + margin, high.y),
                ];
                return Transform::fit(&corners, size);
            }
            if self.blank {
                return Transform::fit(&self.built(), size);
            }
            let [(left, right), (bottom, top)] =
                self.extent.unwrap_or([(-7500.0, 7500.0), (0.0, 0.0)]);
            let heights = self.levels.iter().map(|l| l.at);
            let (bottom, top) = heights.fold((bottom, top), |(a, b), z| (a.min(z), b.max(z)));
            // Room at the sides for the names of levels.
            let margin = (right - left) * 0.1;
            let corners = [
                Point2::new(left - margin, bottom - 500.0),
                Point2::new(right + margin, top + 500.0),
            ];
            Transform::fit(&corners, size)
        })
    }

    fn flat_view(&self, scene: &Scene, size: Size) -> FlatView {
        let transform = self.transform(size);
        let centre = transform.to_model(Point::new(size.width / 2.0, size.height / 2.0), size);
        let (fx, fy) = self.plane.forward();
        FlatView {
            centre: scene.locate(self.plane.point(centre.x, self.range.0), centre.y),
            forward: Vec3::new(fx as f32, fy as f32, 0.0),
            half_height: (transform.scale() / 2000.0) as f32 * size.height,
            depth: (self.range.1 / 1000.0) as f32,
            steps: self.steps_round(centre.x),
        }
    }

    /// How far beyond the plane it cuts, at a place across.
    fn starts_at(&self, across: f64) -> f64 {
        let mut steps = self.steps.iter();
        let step = steps.find(|s| across >= s.from && across < s.to);
        step.map_or(self.range.0, |s| s.beyond)
    }

    /// Its parts as the renderer has them, about a place across.
    /// How far across the view each part of a section that jogs meets the
    /// next. None if it is straight.
    pub fn joins(&self) -> Vec<f64> {
        let steps = self.steps.iter().skip(1);
        steps.map(|s| s.from).collect()
    }

    fn steps_round(&self, centre: f64) -> [[f32; 3]; paramaxis_core::MOST_STEPS] {
        let mut steps = paramaxis_view::NO_STEPS;
        if self.steps.len() > 1 {
            for (to, step) in steps.iter_mut().zip(&self.steps) {
                let measures = [
                    step.from - centre,
                    step.to - centre,
                    step.beyond - self.range.0,
                ];
                *to = measures.map(|v| (v / 1000.0) as f32);
            }
        }
        steps
    }

    pub fn view<'a>(
        &'a self,
        (scene, model): (&'a Arc<Scene>, &'a BuildingModel),
        selected: &'a Arc<BTreeSet<ElementId>>,
        tool: Option<&'a LevelTool>,
        draws: Option<Draws<'a>>,
        picking: bool,
    ) -> Element<'a, Message> {
        let built = shader(Model {
            elevation: self,
            scene,
            selected,
        });
        let overlay = canvas::Canvas::new(Overlay {
            elevation: self,
            model,
            scene,
            selected,
            tool,
            draws,
            picking,
        });
        stack![
            built.width(Fill).height(Fill),
            overlay.width(Fill).height(Fill)
        ]
        .into()
    }
}

/// The GPU's part of the view.
struct Model<'a> {
    elevation: &'a Elevation,
    scene: &'a Arc<Scene>,
    selected: &'a Arc<BTreeSet<ElementId>>,
}

impl shader::Program<Message> for Model<'_> {
    type State = ();
    type Primitive = viewport::Primitive;

    fn draw(&self, _: &(), _: mouse::Cursor, bounds: Rectangle) -> viewport::Primitive {
        let view = self.elevation.flat_view(self.scene, bounds.size());
        viewport::Primitive {
            key: self.elevation.source.key(),
            scene: self.scene.clone(),
            projection: Projection::Flat(view),
            selected: self.selected.clone(),
            style: self.elevation.style,
            sight: self.elevation.sight(),
            sun: self.elevation.sun,
            sky: Arc::default(),
            pens: self.elevation.pens.clone(),
            dark: crate::plan::is_dark(),
            only_shadows: None,
        }
    }
}

/// Everything drawn over the model, and all the input.
struct Overlay<'a> {
    elevation: &'a Elevation,
    model: &'a BuildingModel,
    scene: &'a Arc<Scene>,
    selected: &'a Arc<BTreeSet<ElementId>>,
    tool: Option<&'a LevelTool>,
    draws: Option<Draws<'a>>,
    /// Whether a click selects. Other tools have no use for this view.
    picking: bool,
}

/// Something that may be on its way elsewhere.
struct Held {
    id: ElementId,
    /// Where the pointer started, and where it is.
    start: Point,
    at: Point,
    has_moved: bool,
    drag: SideDrag,
    /// Whether it can only go across, as grids do.
    is_upright: bool,
    /// Whether it can only go up and down, as level planes do.
    is_level: bool,
    /// A distance typed on the way, to go that far and not to the pointer.
    typed: String,
}

#[derive(Default)]
struct State {
    pan: Option<Drag>,
    /// A level being dragged: where the pointer started, and whether it has moved.
    level: Option<(ElementId, Point, bool)>,
    /// The same for the name of one, with the side that it is at.
    name: Option<(ElementId, usize, Point, bool)>,
    held: Option<Held>,
    note: Option<notes::Held>,
    /// Where a click or a box was begun, and what was there.
    press: Option<(Point, Option<ElementId>)>,
    /// The edge of the frame that is held.
    edge: Option<usize>,
    /// The edge of a callout that is held, or all of it, and where it was last.
    callout: Option<(usize, Point2)>,
    /// The last click, as the next may make a double one.
    last: Option<(Instant, Point)>,
    modifiers: keyboard::Modifiers,
}

impl Overlay<'_> {
    fn sketching(&self, state: &State, at: Point, size: Size) -> Pointer {
        let view = self.elevation.transform(size);
        Pointer {
            at: view.to_model(at, size),
            reach: f64::from(REACH) * view.scale(),
            orthogonal: state.modifiers.shift(),
        }
    }

    fn drawn_at(&self, at: Point2, reach: f64) -> Point2 {
        match self.draws {
            Some(Draws::Draft(tool)) if tool.kind.picks_edges() => at,
            Some(Draws::Modify(_, tool)) if tool.op == paramaxis_tools::Op::MirrorPick => at,
            Some(
                Draws::Edges(_)
                | Draws::Curtain(_)
                | Draws::Trim(_)
                | Draws::Dimension(..)
                | Draws::Tag(..),
            ) => at,
            _ => self.elevation.snapped(at, reach),
        }
    }

    /// The writing that is selected, if nothing else is.
    fn note(&self) -> Option<(ElementId, notes::Chosen<'_>)> {
        let is_free = self.picking && self.tool.is_none() && self.draws.is_none();
        is_free.then(|| notes::chosen(&self.elevation.marks, self.selected))?
    }

    /// Where the frame is on the screen: left, top, right and bottom. `None`
    /// while its edges are not to be dragged.
    fn frame_on_screen(&self, size: Size) -> Option<[f32; 4]> {
        let is_free = self.picking && self.tool.is_none() && self.draws.is_none();
        let frame = self.elevation.frame.filter(|_| is_free);
        let [low, high] = frame.filter(|_| !self.elevation.hides_frame)?;
        let view = self.elevation.transform(size);
        let (a, b) = (view.to_screen(low, size), view.to_screen(high, size));
        Some([a.x, b.y, b.x, a.y])
    }

    /// Every corner of its outline there, if it is no rectangle.
    fn shape_on_screen(&self, size: Size) -> Option<Vec<Point>> {
        let view = self.elevation.transform(size);
        let shape = self.elevation.shape.as_ref()?;
        Some(shape.iter().map(|q| view.to_screen(*q, size)).collect())
    }

    fn edge_at(&self, at: Point, size: Size) -> Option<usize> {
        let edges = self.frame_on_screen(size)?;
        match self.shape_on_screen(size) {
            Some(corners) => cropping::nearest_corner(&corners, at),
            None => cropping::nearest(edges, at, size),
        }
    }

    /// The callout whose outline is under the pointer, while things are picked.
    fn callout_at(&self, at: Point, size: Size) -> Option<&Callout> {
        let is_free = self.picking && self.tool.is_none() && self.draws.is_none();
        let view = self.elevation.transform(size);
        let pointer = Pointer {
            at: view.to_model(at, size),
            reach: f64::from(REACH) * view.scale(),
            orthogonal: false,
        };
        self.elevation.callout_at(pointer).filter(|_| is_free)
    }

    /// The callout that was chosen, and where it is on the screen.
    fn callout_on_screen(&self, size: Size) -> Option<(&Callout, [f32; 4])> {
        let is_free = self.picking && self.tool.is_none() && self.draws.is_none();
        let callout = self.elevation.chosen_callout();
        let callout = callout.filter(|_| is_free && self.selected.is_empty())?;
        Some((
            callout,
            callout.on_screen(self.elevation.transform(size), size),
        ))
    }

    /// What of that would be dragged from a place.
    fn callout_edge_at(&self, at: Point, size: Size) -> Option<usize> {
        let (callout, edges) = self.callout_on_screen(size)?;
        let whole = || {
            let under = self.callout_at(at, size)?;
            (under.id == callout.id).then_some(callouts::WHOLE)
        };
        cropping::nearest(edges, at, size).or_else(whole)
    }

    /// The levels that can be picked.
    fn free_levels(&self) -> impl Iterator<Item = &Datum> {
        let on = self.elevation;
        let all = on.levels.iter();
        all.filter(|l| !on.skip.contains(&l.id) && on.rises_to(l.at))
    }

    fn name_of(&self, level: &Datum, side: usize, size: Size) -> LevelName {
        let view = self.elevation.transform(size);
        let y = view.to_screen(Point2::new(0.0, level.at), size).y;
        level.names().at(side, level.at, y, size.width)
    }

    /// The level whose name is under the pointer, and the side it is at.
    fn name_under(&self, at: Point, size: Size) -> Option<(ElementId, usize)> {
        let names = self.free_levels().flat_map(|l| [(l, 0), (l, 1)]);
        let mut names = names.filter(|(l, side)| l.bubbles[*side]);
        let (level, side) = names.find(|(l, side)| self.name_of(l, *side, size).is_at(at))?;
        Some((level.id, side))
    }

    /// The level that is selected by itself, which has boxes to tick.
    fn ticked(&self) -> Option<&Datum> {
        let id = self.selected.first().filter(|_| self.selected.len() == 1)?;
        let is_free = self.picking && self.tool.is_none() && self.draws.is_none();
        self.free_levels().find(|l| is_free && l.id == *id)
    }

    /// Those of what is selected that are held where they are, and where
    /// their pins are on the screen.
    fn pins(&self, size: Size) -> Vec<(ElementId, Point)> {
        // More would hide what they are on.
        const MOST: usize = 50;
        if self.tool.is_some() || self.draws.is_some() || !self.picking {
            return vec![];
        }
        let pinned = self
            .selected
            .iter()
            .filter(|id| self.elevation.pinned.contains(id));
        let pinned: Vec<_> = pinned.take(MOST).copied().collect();
        if pinned.is_empty() {
            return vec![];
        }
        let boxes = side_boxes(self.model, &self.elevation.plane);
        let view = self.elevation.transform(size);
        let places = pinned.into_iter().filter_map(|id| {
            let [p, q] = boxes.get(&id)?;
            let middle = Point2::new((p.x + q.x) / 2.0, (p.y + q.y) / 2.0);
            Some((id, view.to_screen(middle, size)))
        });
        places.collect()
    }

    fn tick_at(&self, at: Point, size: Size) -> Option<Message> {
        let level = self.ticked()?;
        let is_near = |side: &usize| self.name_of(level, *side, size).tick.distance(at) <= 9.0;
        let side = (0..2).find(is_near)?;
        Some(Message::LevelBubble(level.id, side, !level.bubbles[side]))
    }

    /// How far above its level a name that is dragged goes, in whole
    /// millimetres on paper, and back in line if it is nearly so.
    fn lifted(&self, level: &Datum, side: usize, start: Point, at: Point) -> f64 {
        let by = f64::from((start.y - at.y) / plan::PER_PAPER);
        let above = (level.elbows[side] + by).round().clamp(-200.0, 200.0);
        if above.abs() < 3.0 { 0.0 } else { above }
    }

    fn level_under(&self, at: Point, size: Size) -> Option<ElementId> {
        let view = self.elevation.transform(size);
        let gap = |l: &Datum| (view.to_screen(Point2::new(0.0, l.at), size).y - at.y).abs();
        let levels = self.free_levels().map(|l| (gap(l), l.id));
        levels
            .filter(|(gap, _)| *gap <= REACH / 2.0)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, id)| id)
    }

    fn pick(&self, at: Point, size: Size) -> Option<ElementId> {
        let view = self.elevation.transform(size);
        let here = view.to_model(at, size);
        let across = here.x;
        let reach = f64::from(REACH) / 2.0 * view.scale();
        let free = |id: &ElementId| !self.elevation.skip.contains(id);
        if !self.elevation.reaches(here.x) || !self.elevation.rises_to(here.y) {
            return None;
        }
        let mut marks = self.elevation.marks.iter().rev().filter(|(id, _)| free(id));
        if let Some((id, _)) = marks.find(|(_, m)| m.is_at(here, 250.0, reach)) {
            return Some(*id);
        }
        if !self.elevation.keeps(here) {
            return None;
        }
        let planes = self.elevation.planes.iter();
        let planes = self.elevation.grids.iter().chain(planes);
        let mut planes = planes.filter(|p| (p.at - across).abs() <= reach / 2.0 && free(&p.id));
        if let Some(plane) = planes.next() {
            return Some(plane.id);
        }
        let slants = self.elevation.slants.iter();
        let mut slants = slants.filter(|s| s.gap(here) <= reach / 2.0 && free(&s.id));
        if let Some(slant) = slants.next() {
            return Some(slant.id);
        }
        self.pick_built(at, size)
    }

    /// The nearest thing built at a place.
    fn pick_built(&self, at: Point, size: Size) -> Option<ElementId> {
        let view = self.elevation.transform(size);
        let here = view.to_model(at, size);
        if !self.elevation.keeps(here)
            || !self.elevation.reaches(here.x)
            || !self.elevation.rises_to(here.y)
        {
            return None;
        }
        let (across, height) = (here.x, here.y);
        let free = |id: &ElementId| !self.elevation.skip.contains(id);
        // Cut faces are on the plane itself, so nothing is in front of them.
        let faces = self.elevation.faces.iter();
        let faces = faces.filter(|f| f.contains(across, height) && free(&f.id));
        faces.map(|f| f.id).next_back().or_else(|| {
            let ndc = Vec2::new(
                at.x / size.width * 2.0 - 1.0,
                1.0 - at.y / size.height * 2.0,
            );
            let flat = self.elevation.flat_view(self.scene, size);
            let ray = flat.ray(ndc, size.width / size.height);
            let skip = &self.elevation.skip;
            self.scene.pick_but(ray, self.elevation.sight(), skip)
        })
    }

    /// What a box takes in, out of what can be seen: all that is inside, or
    /// also what it touches if drawn leftwards.
    fn caught(&self, from: Point, to: Point, size: Size) -> Vec<ElementId> {
        let on = self.elevation;
        let is_crossing = to.x < from.x;
        let view = on.transform(size);
        let (a, b) = (view.to_model(from, size), view.to_model(to, size));
        let low = Point2::new(a.x.min(b.x), a.y.min(b.y));
        let high = Point2::new(a.x.max(b.x), a.y.max(b.y));
        let is_in = |seen: &SideBox| is_within(seen, [low, high], is_crossing);
        let free = |id: &ElementId| !on.skip.contains(id);
        let drawn = on
            .marks
            .iter()
            .filter_map(|(id, m)| Some((*id, mark_box(m)?)));
        let upright = on.grids.iter().chain(&on.planes);
        let upright = upright.filter(|_| is_crossing && b.x != a.x);
        let upright = upright.filter(|d| d.at >= low.x && d.at <= high.x);
        let levels = on.levels.iter().filter(|_| is_crossing);
        let levels = levels.filter(|l| l.at >= low.y && l.at <= high.y && on.rises_to(l.at));
        let slants = on.slants.iter();
        let slants = slants.filter(|s| is_crossing && s.crosses([low, high]));
        let mut caught: BTreeSet<_> = drawn
            .filter(|(_, seen)| is_in(seen))
            .map(|(id, _)| id)
            .chain(upright.chain(levels).map(|d| d.id))
            .chain(slants.map(|s| s.id))
            .filter(free)
            .collect();

        // Looking at places all over it finds most of what is in front, and
        // closer looks at the rest find what is small or mostly hidden.
        let boxes = side_boxes(self.model, &on.plane);
        let mut rest: BTreeMap<_, _> = boxes
            .into_iter()
            .filter(|(id, seen)| free(id) && is_in(seen))
            .collect();
        let mut look = |[p, q]: SideBox, count: usize, rest: &mut BTreeMap<_, SideBox>, only| {
            for i in 0..count * count {
                let part = |i: usize| (i as f64 + 0.5) / count as f64;
                let (x, y) = (part(i % count), part(i / count));
                let at = Point2::new(p.x + (q.x - p.x) * x, p.y + (q.y - p.y) * y);
                if let Some(id) = self.pick_built(view.to_screen(at, size), size)
                    && rest.remove(&id).is_some()
                {
                    caught.insert(id);
                }
                if rest.is_empty() || only_gone(only, rest) {
                    return;
                }
            }
        };
        let within = |[p, q]: SideBox| {
            [
                Point2::new(p.x.max(low.x), p.y.max(low.y)),
                Point2::new(q.x.min(high.x), q.y.min(high.y)),
            ]
        };
        look([low, high], 24, &mut rest, None);
        // Enough for any drawing that can be made out, and still at once.
        for (id, seen) in rest.clone().into_iter().take(400) {
            if rest.contains_key(&id) {
                look(within(seen), 5, &mut rest, Some(id));
            }
        }
        caught.into_iter().collect()
    }

    /// What can be dragged from a place: anything that is selected, unless a
    /// click is to add to that.
    fn held_at(&self, id: ElementId, (start, size): (Point, Size), choice: Choice) -> Option<Held> {
        let on = self.elevation;
        let is_chosen = self.selected.contains(&id);
        if choice != Choice::Replace || !(is_chosen || on.drags) {
            return None;
        }
        let moving = |other: &ElementId| match is_chosen {
            true => self.selected.contains(other),
            false => *other == id,
        };
        let mut boxes = side_boxes(self.model, &on.plane);
        let drawn = on.marks.iter();
        boxes.extend(drawn.filter_map(|(id, mark)| Some((*id, mark_box(mark)?))));
        // Grids and planes as far as they are drawn, though not to line up with.
        let upright = on.grids.iter().chain(&on.planes);
        let [low, high] = on.built();
        let strips = upright.filter(|d| moving(&d.id)).map(|d| {
            let seen = [Point2::new(d.at, low.y), Point2::new(d.at, high.y)];
            (d.id, seen)
        });
        let strips: Vec<_> = strips.collect();
        let is_upright =
            !strips.is_empty() && strips.len() == boxes_moving(&boxes, moving) + strips.len();
        boxes.extend(strips);
        // What slopes goes by where it was taken hold of, and not by its ends.
        let view = on.transform(size);
        let here = view.to_model(start, size);
        let slants: Vec<_> = on.slants.iter().filter(|s| moving(&s.id)).collect();
        let is_level = slants.iter().all(|s| s.line.start.y == s.line.end.y) && !slants.is_empty();
        let is_level = is_level && boxes_moving(&boxes, moving) == 0;
        boxes.extend(slants.iter().map(|s| (s.id, [s.nearest(here); 2])));
        // Its own doors and windows go with a wall.
        let walls = self.model.walls().iter().filter(|(id, _)| moving(id));
        let carried: BTreeSet<_> = walls
            .flat_map(|(_, w)| w.openings().iter().map(|o| o.id))
            .collect();
        let (own, others): (Vec<_>, Vec<_>) = boxes
            .into_iter()
            .filter(|(id, _)| moving(id) || !carried.contains(id))
            .partition(|(id, _)| moving(id));
        let others = others.into_iter().map(|(_, seen)| seen);
        let others = others.filter(|[a, b]| {
            let (x, z) = ((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
            on.keeps(Point2::new(x, z))
        });
        let upright = on.grids.iter().chain(&on.planes);
        let across: Vec<_> = upright.filter(|d| !moving(&d.id)).map(|d| d.at).collect();
        let level = on.slants.iter().filter(|s| !moving(&s.id));
        let level = level.filter(|s| s.line.start.y == s.line.end.y);
        let heights = on.levels.iter().map(|d| d.at);
        let heights = heights.chain(level.map(|s| s.line.start.y));
        Some(Held {
            id,
            start,
            at: start,
            has_moved: false,
            is_upright,
            is_level,
            typed: String::new(),
            drag: SideDrag::new(
                own.into_iter().map(|(_, seen)| seen).collect(),
                others,
                across,
                heights,
            ),
        })
    }

    /// How far something held has been taken.
    fn moved(&self, held: &Held, state: &State, size: Size) -> SideMove {
        let view = self.elevation.transform(size);
        let (from, to) = (
            view.to_model(held.start, size),
            view.to_model(held.at, size),
        );
        let by = (to.x - from.x, to.y - from.y);
        let reach = f64::from(REACH) * view.scale();
        let by = match (held.is_upright, held.is_level) {
            (true, _) => (by.0, 0.0),
            (_, true) => (0.0, by.1),
            _ => by,
        };
        let moved = held.drag.moved(by, reach, state.modifiers.shift());
        match typed(&held.typed) {
            // That far, the way that the pointer has mostly gone.
            Some(length) if by.0.abs() >= by.1.abs() => SideMove {
                across: length.copysign(length * by.0),
                ..SideMove::default()
            },
            Some(length) => SideMove {
                up: length.copysign(length * by.1),
                ..SideMove::default()
            },
            None => moved,
        }
    }

    /// Where what is held would go, and what it has lined up with.
    fn draw_held(&self, frame: &mut Frame, held: &Held, by: SideMove, view: Transform) {
        let size = frame.size();
        let screen = |x, z| view.to_screen(Point2::new(x, z), size);
        for [low, high] in &held.drag.boxes {
            let (a, b) = (
                screen(low.x + by.across, high.y + by.up),
                screen(high.x + by.across, low.y + by.up),
            );
            let path = Path::rectangle(a, Size::new(b.x - a.x, b.y - a.y));
            frame.fill(&path, ACCENT.scale_alpha(0.15));
            frame.stroke(&path, stroke(ACCENT, 1.2));
        }
        if let Some(x) = by.on[0] {
            let x = screen(x, 0.0).x;
            let line = Path::line(Point::new(x, 0.0), Point::new(x, size.height));
            frame.stroke(&line, dashed(ACCENT));
        }
        if let Some(z) = by.on[1] {
            let y = screen(0.0, z).y;
            let line = Path::line(Point::new(0.0, y), Point::new(size.width, y));
            frame.stroke(&line, dashed(ACCENT));
        }
        let Some([low, high]) = held.drag.boxes.first() else {
            return;
        };
        let number = |v: f64| crate::properties::number(v.abs(), "");
        let across = match by.across {
            0.0 => None,
            x if x < 0.0 => Some(format!("{} left", number(x))),
            x => Some(format!("{} right", number(x))),
        };
        let up = match by.up {
            0.0 => None,
            z if z < 0.0 => Some(format!("{} down", number(z))),
            z => Some(format!("{} up", number(z))),
        };
        let said: Vec<_> = match held.typed.is_empty() {
            true => across.into_iter().chain(up).collect(),
            false => vec![format!("{}|", held.typed)],
        };
        if !said.is_empty() {
            let middle = (low.x + high.x) / 2.0 + by.across;
            let top = screen(middle, high.y + by.up);
            // Kept in sight, even if its top is not.
            let y = (top.y - 14.0).clamp(14.0, (size.height - 14.0).max(14.0));
            label(frame, said.join(", "), Point::new(top.x, y), ACCENT);
        }
    }

    /// Where a level being dragged has got to.
    fn dragged_to(&self, at: Point, size: Size) -> f64 {
        let view = self.elevation.transform(size);
        round_elevation(view.to_model(at, size).y, f64::from(REACH) * view.scale())
    }
}

impl canvas::Program<Message> for Overlay<'_> {
    type State = State;

    fn update(
        &self,
        state: &mut State,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        let size = bounds.size();
        let publish = |message| Some(canvas::Action::publish(message));
        let inside = cursor.position_in(bounds);
        let view = self.elevation.transform(size);
        let reach = f64::from(REACH) * view.scale();
        match *event {
            Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                state.modifiers = modifiers;
                None
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let at = inside?;
                if let Some(edge) = self.edge_at(at, size) {
                    state.edge = Some(edge);
                    return Some(canvas::Action::capture());
                }
                if self.tool.is_some() {
                    let z = view.to_model(at, size).y;
                    return publish(Message::Clicked(z, reach)).map(canvas::Action::and_capture);
                }
                if matches!(self.draws, Some(Draws::Sketch(_))) {
                    let pointer = self.sketching(state, at, size);
                    return publish(Message::Sketched(pointer, Choice::from(state.modifiers)))
                        .map(canvas::Action::and_capture);
                }
                if self.draws.is_some() {
                    let at = self.drawn_at(view.to_model(at, size), reach);
                    return publish(Message::Drew(at, reach)).map(canvas::Action::and_capture);
                }
                if !self.picking {
                    return None;
                }
                if let Some((_, shape)) = self.note()
                    && let Some(held) =
                        notes::held_at(shape, self.elevation.scale.into(), (view, size), at)
                {
                    state.note = Some(held);
                    return Some(canvas::Action::capture());
                }
                let now = Instant::now();
                let is_double = state.last.take().is_some_and(|(then, place)| {
                    now - then < plan::DOUBLE_CLICK && place.distance(at) < plan::BOX_THRESHOLD
                });
                state.last = (!is_double).then_some((now, at));
                let callout = self.callout_at(at, size).map(|c| c.id);
                if let Some(id) = callout.filter(|_| is_double) {
                    return publish(Message::Opened(id)).map(canvas::Action::and_capture);
                }
                if is_double
                    && let Some(id) = self.pick(at, size)
                    && self.elevation.referring.contains(&id)
                {
                    return publish(Message::Opened(id)).map(canvas::Action::and_capture);
                }
                if let Some(edge) = self.callout_edge_at(at, size) {
                    state.callout = Some((edge, view.to_model(at, size)));
                    return Some(canvas::Action::capture());
                }
                if let Some(id) = callout {
                    return publish(Message::Callout(id)).map(canvas::Action::and_capture);
                }
                let choice = Choice::from(state.modifiers);
                let pins = self.pins(size).into_iter();
                if let Some((id, _)) = pins.into_iter().find(|(_, p)| p.distance(at) <= 10.0) {
                    return publish(Message::Unpin(id)).map(canvas::Action::and_capture);
                }
                if let Some(message) = self.tick_at(at, size) {
                    return publish(message).map(canvas::Action::and_capture);
                }
                if let Some((level, side)) = self.name_under(at, size) {
                    state.name = Some((level, side, at, false));
                    return publish(Message::Picked(Some(level), choice))
                        .map(canvas::Action::and_capture);
                }
                if let Some(level) = self.level_under(at, size) {
                    state.level = Some((level, at, false));
                    return publish(Message::Picked(Some(level), choice))
                        .map(canvas::Action::and_capture);
                }
                let picked = self.pick(at, size);
                if let Some(held) = picked.and_then(|id| self.held_at(id, (at, size), choice)) {
                    // Whether that is a click is known once it is let go.
                    state.held = Some(held);
                    return Some(canvas::Action::capture());
                }
                state.press = Some((at, picked));
                Some(canvas::Action::capture())
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if state.press.is_some() =>
            {
                let (start, picked) = state.press.take()?;
                let end = cursor.position_from(bounds.position())?;
                let choice = Choice::from(state.modifiers);
                let message = match start.distance(end) >= plan::BOX_THRESHOLD {
                    true => Message::Boxed(self.caught(start, end, size), choice),
                    false => Message::Picked(picked, choice),
                };
                publish(message).map(canvas::Action::and_capture)
            }
            Event::Mouse(mouse::Event::ButtonPressed(button)) => {
                inside?;
                state.pan = Some(Drag::new(button, cursor.position()?));
                Some(canvas::Action::capture())
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if state.callout.is_some() =>
            {
                state.callout = None;
                publish(Message::CalloutMoved).map(canvas::Action::and_capture)
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if state.edge.is_some() =>
            {
                state.edge = None;
                publish(Message::Cropped).map(canvas::Action::and_capture)
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if state.note.is_some() =>
            {
                let (id, shape) = self.note()?;
                match state.note.take()?.done(shape, self.elevation.scale.into()) {
                    Some(note) => {
                        publish(Message::NoteTo(id, note)).map(canvas::Action::and_capture)
                    }
                    None => Some(canvas::Action::request_redraw().and_capture()),
                }
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Escape),
                ..
            }) if state.note.is_some() => {
                state.note = None;
                Some(canvas::Action::request_redraw().and_capture())
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if state.held.is_some() =>
            {
                let held = state.held.take()?;
                if !held.has_moved {
                    let picked = Message::Picked(Some(held.id), Choice::Replace);
                    return publish(picked).map(canvas::Action::and_capture);
                }
                let by = self.moved(&held, state, size);
                match (by.across, by.up) {
                    (0.0, 0.0) => Some(canvas::Action::request_redraw()),
                    _ => publish(Message::Moved(held.id, by)),
                }
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Escape),
                ..
            }) if state.held.is_some() || state.press.is_some() || state.name.is_some() => {
                state.held = None;
                state.name = None;
                state.press = None;
                Some(canvas::Action::request_redraw().and_capture())
            }
            Event::Keyboard(keyboard::Event::KeyPressed { ref key, .. })
                if state.held.as_ref().is_some_and(|h| h.has_moved) =>
            {
                use keyboard::key::Named;
                let held = state.held.as_mut()?;
                match key {
                    keyboard::Key::Named(Named::Backspace) => drop(held.typed.pop()),
                    keyboard::Key::Named(Named::Enter) => {
                        let held = state.held.take()?;
                        let by = self.moved(&held, state, size);
                        return publish(Message::Moved(held.id, by))
                            .map(canvas::Action::and_capture);
                    }
                    keyboard::Key::Character(c) => {
                        let wanted = |c: &char| c.is_ascii_digit() || ".m".contains(*c);
                        held.typed.extend(c.chars().filter(wanted));
                    }
                    _ => return None,
                }
                Some(canvas::Action::request_redraw().and_capture())
            }
            Event::Mouse(mouse::Event::ButtonReleased(button)) => {
                if state.pan.as_ref().is_some_and(|d| d.button() == button) {
                    let Some(at) = state.pan.take()?.clicked() else {
                        return Some(canvas::Action::capture());
                    };
                    let local = at - (bounds.position() - Point::ORIGIN);
                    if let Some(callout) = self.callout_at(local, size) {
                        return publish(Message::CalloutMenu(callout.id, at))
                            .map(canvas::Action::and_capture);
                    }
                    let named = self.name_under(local, size).map(|(id, _)| id);
                    let under = named.or_else(|| self.level_under(local, size));
                    let under = under.or_else(|| self.pick(local, size));
                    return publish(Message::Menu(under, at)).map(canvas::Action::and_capture);
                }
                if let Some((id, side, start, moved)) = state.name.take() {
                    let at = cursor.position_from(bounds.position())?;
                    let level = self.free_levels().find(|l| l.id == id && moved)?;
                    let to = self.lifted(level, side, start, at);
                    return match to == level.elbows[side] {
                        true => Some(canvas::Action::request_redraw()),
                        false => publish(Message::LevelElbow(id, side, to)),
                    };
                }
                let (level, _, moved) = state.level.take()?;
                let at = cursor.position_from(bounds.position())?;
                moved.then(|| {
                    let to = self.dragged_to(at, size);
                    canvas::Action::publish(Message::LevelDragged(level, to))
                })
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                if let Some(edge) = state.edge {
                    let at = position - (bounds.position() - Point::ORIGIN);
                    let to = view.to_model(at, size);
                    let shape = self.elevation.shape.as_ref();
                    let frame = cropping::dragged(self.elevation.frame?, shape, edge, to);
                    return publish(Message::CropTo(frame, view));
                }
                if let Some((edge, from)) = state.callout {
                    let (callout, _) = self.callout_on_screen(size)?;
                    let to = view.to_model(position - (bounds.position() - Point::ORIGIN), size);
                    state.callout = Some((edge, to));
                    let part = callout.dragged(edge, from, to);
                    return publish(Message::CalloutTo(callout.id, part, view));
                }
                if let Some(held) = &mut state.note {
                    let at = position - (bounds.position() - Point::ORIGIN);
                    held.drag(at, view.to_model(at, size));
                    return Some(canvas::Action::request_redraw().and_capture());
                }
                if let Some(drag) = &mut state.pan {
                    let moved = drag.moved(position)?;
                    return publish(Message::ViewChanged(view.panned(moved)));
                }
                if state.press.is_some() {
                    return Some(canvas::Action::request_redraw());
                }
                if let Some(held) = &mut state.held {
                    held.at = cursor.position_from(bounds.position())?;
                    held.has_moved |= held.start.distance(held.at) > DRAG_THRESHOLD;
                    return Some(canvas::Action::request_redraw());
                }
                if let Some((_, _, start, moved)) = &mut state.name {
                    let at = cursor.position_from(bounds.position())?;
                    *moved |= start.distance(at) > DRAG_THRESHOLD;
                    return Some(canvas::Action::request_redraw());
                }
                if let Some((_, start, moved)) = &mut state.level {
                    let at = cursor.position_from(bounds.position())?;
                    *moved |= start.distance(at) > DRAG_THRESHOLD;
                    return Some(canvas::Action::request_redraw());
                }
                if matches!(self.draws, Some(Draws::Sketch(_))) {
                    return publish(Message::Sketching(self.sketching(state, inside?, size)));
                }
                if self.draws.is_some() {
                    let at = self.drawn_at(view.to_model(inside?, size), reach);
                    return publish(Message::Drawing(at, reach));
                }
                self.tool?;
                publish(Message::Pointer(view.to_model(inside?, size).y, reach))
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let view = view.scrolled(delta, inside?, size);
                publish(Message::ViewChanged(view)).map(canvas::Action::and_capture)
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        state: &State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let size = bounds.size();
        let view = self.elevation.transform(size);
        let screen = |x, z| view.to_screen(Point2::new(x, z), size);
        let mut frame = Frame::new(renderer, size);

        let outlines = |faces: &[&CutFace]| {
            Path::new(|path| {
                for f in faces {
                    let mut corners = f.outline.iter().map(|(x, z)| screen(*x, *z));
                    if let Some(first) = corners.next() {
                        path.move_to(first);
                        corners.for_each(|p| path.line_to(p));
                        path.close();
                    }
                }
            })
        };
        let (chosen, rest): (Vec<_>, Vec<_>) =
            (self.elevation.faces.iter()).partition(|f| self.selected.contains(&f.id));
        for (faces, fill) in [(rest, CUT_FILL), (chosen, ACCENT.scale_alpha(0.5))] {
            let path = outlines(&faces);
            let inks = &self.elevation.inks;
            let (own, usual): (Vec<_>, Vec<_>) =
                faces.into_iter().partition(|f| inks.contains_key(&f.id));
            let linework = &self.elevation.linework;
            let (relined, usual): (Vec<_>, Vec<_>) =
                usual.into_iter().partition(|f| linework.is_on(f.id));
            frame.stroke(&outlines(&usual), stroke(INK, 3.0));
            let (own, also): (Vec<_>, Vec<_>) =
                own.into_iter().partition(|f| !linework.is_on(f.id));
            let mut over = vec![];
            for face in relined.into_iter().chain(also) {
                let mut line = inks
                    .get(&face.id)
                    .map_or(stroke(INK, 1.5), |i| i.stroke(1.5));
                line.width *= 2.0;
                for (own, run) in linework.runs_of(face.id, &self.elevation.cut_outline(face)) {
                    let path = Path::new(|path| {
                        for (i, q) in run.iter().enumerate() {
                            let at = Point2::new(q[0], q[1]);
                            let at = screen(self.elevation.plane.across(at), q[2]);
                            match i {
                                0 => path.move_to(at),
                                _ => path.line_to(at),
                            }
                        }
                    });
                    match own {
                        None => frame.stroke(&path, line),
                        Some(own) => over.push((path, own.stroke(1.0))),
                    }
                }
            }
            for face in own {
                let mut line = inks[&face.id].stroke(1.5);
                // Half of it is under the fill.
                line.width *= 2.0;
                frame.stroke(&outlines(&[face]), line);
            }
            frame.fill(&path, tone(fill));
            for (path, line) in over {
                frame.stroke(&path, line);
            }
        }
        let layers = &self.elevation.layers;
        if self.elevation.style.is_colored() {
            for (face, coat) in &layers.faces {
                if let Some(coat) = coat.filter(|_| !self.selected.contains(&face.id)) {
                    frame.fill(&outlines(&[face]), plan::cut_color(coat, plan::is_dark()));
                }
            }
        }
        // Sections have no scale until they are on a sheet.
        const SCALE: f64 = 50.0;
        let hatched = layers.faces.iter().filter_map(|(face, coat)| {
            let corners = face.outline.iter().map(|(x, z)| Point2::new(*x, *z));
            Some((vec![corners.collect()], coat.as_ref()?.hatch))
        });
        plan::draw_hatches(&mut frame, hatched, &self.elevation.patterns, view, SCALE);
        for (_, [a, b]) in &layers.joints {
            let line = Path::line(screen(a.0, a.1), screen(b.0, b.1));
            frame.stroke(&line, stroke(INK, 1.0));
        }
        if let Some((left, right)) = self.elevation.crop {
            let (a, b) = (screen(left, 0.0).x, screen(right, 0.0).x);
            let full = |width: f32| Size::new(width.max(0.0), size.height);
            frame.fill_rectangle(Point::ORIGIN, full(a), tone(SHEET));
            frame.fill_rectangle(Point::new(b, 0.0), full(size.width - b), tone(SHEET));
        }
        let corners = self.shape_on_screen(size);
        let kept = self.elevation.frame.map(|[low, high]| {
            let (a, b) = (screen(low.x, low.y), screen(high.x, high.y));
            let edges = [a.x, b.y, b.x, a.y];
            cropping::cover(&mut frame, edges, tone(SHEET));
            let shape = Rectangle::new(Point::new(a.x, b.y), Size::new(b.x - a.x, a.y - b.y));
            if let Some(corners) = &corners {
                cropping::cover_round(&mut frame, shape, corners, tone(SHEET));
            }
            if !self.elevation.hides_frame {
                let path = match &self.elevation.shape {
                    Some(shape) => plan::outline(shape, view, size),
                    None => Path::rectangle(shape.position(), shape.size()),
                };
                frame.stroke(&path, dashed(FAINT));
            }
            shape
        });

        let reaches = |d: &&Datum| self.elevation.reaches(d.at);
        for grid in self.elevation.grids.iter().filter(reaches) {
            let x = screen(grid.at, 0.0).x;
            let color = self.color_of(grid.id);
            frame.stroke(
                &Path::line(Point::new(x, 28.0), Point::new(x, size.height)),
                dashed(color),
            );
            frame.stroke(&Path::circle(Point::new(x, 16.0), 11.0), stroke(color, 1.0));
            label(&mut frame, grid.name.clone(), Point::new(x, 16.0), color);
        }
        for plane in self.elevation.planes.iter().filter(reaches) {
            let x = screen(plane.at, 0.0).x;
            let chosen = self.selected.contains(&plane.id);
            let color = if chosen { ACCENT } else { plan::REFERENCE };
            let line = Path::line(Point::new(x, 28.0), Point::new(x, size.height));
            frame.stroke(&line, dashed(color));
            label(&mut frame, plane.name.clone(), Point::new(x, 16.0), color);
        }
        let held = state.held.as_ref().filter(|h| h.has_moved);
        for slant in &self.elevation.slants {
            let chosen = self.selected.contains(&slant.id);
            let color = if chosen { ACCENT } else { plan::REFERENCE };
            let is_going = |h: &&Held| h.id == slant.id || chosen && self.selected.contains(&h.id);
            let by = held.filter(is_going).map(|h| self.moved(h, state, size));
            let by = by.unwrap_or_default();
            let corners = [Point::new(0.0, size.height), Point::new(size.width, 0.0)];
            let seen = corners.map(|p| {
                let p = view.to_model(p, size);
                Point2::new(p.x - by.across, p.y - by.up)
            });
            let line = slant.within(seen);
            let place = |p: Point2| screen(p.x + by.across, p.y + by.up);
            let (a, b) = (place(line.start), place(line.end));
            frame.stroke(&Path::line(a, b), dashed(color));
            // Its name is at the left, or at the top or bottom if it is steep.
            let along = |t: f32| Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
            let is_in = |p: &Point| {
                p.x >= 40.0 && p.x <= size.width - 40.0 && p.y >= 24.0 && p.y <= size.height - 12.0
            };
            let mut places = (0..=400).map(|i| along(i as f32 / 400.0));
            if let Some(at) = places.find(is_in) {
                let at = Point::new(at.x, at.y - 10.0);
                label(&mut frame, slant.name.clone(), at, color);
            }
        }
        let levels = self.elevation.levels.iter();
        for level in levels.filter(|l| self.elevation.rises_to(l.at)) {
            let moving = state
                .level
                .filter(|(id, _, moved)| *id == level.id && *moved);
            let at = moving.and_then(|_| cursor.position_from(bounds.position()));
            let (to, color) = match at.map(|at| self.dragged_to(at, size)) {
                Some(to) => (to, ACCENT),
                None => (level.at, self.color_of(level.id)),
            };
            let held = state
                .name
                .filter(|(id, .., moved)| *id == level.id && *moved);
            let held = held.zip(cursor.position_from(bounds.position()));
            let mut names = level.names();
            if let Some(((_, side, start, _), at)) = held {
                names.elbows[side] = self.lifted(level, side, start, at);
            }
            draw_level(&mut frame, names, to, screen(0.0, to).y, color);
        }
        if let Some(level) = self.ticked().filter(|_| state.name.is_none()) {
            for side in 0..2 {
                let tick = self.name_of(level, side, size).tick;
                plan::draw_tick(&mut frame, tick, level.bubbles[side]);
            }
        }
        for (id, place) in self.pins(size) {
            plan::draw_hold(&mut frame, &plan::Message::Unpin(id), place);
        }
        let draw_marks = |frame: &mut Frame, view: Transform| {
            for (id, mark) in &self.elevation.marks {
                let chosen = self.selected.contains(id);
                let own = self.elevation.inks.get(id).copied().unwrap_or(INK.into());
                let ink = if chosen { own.colored(ACCENT) } else { own };
                mark.draw(frame, view, self.elevation.scale, ink);
            }
            for callout in &self.elevation.callouts {
                callout.draw(frame, view, self.elevation.scale);
            }
        };
        // By itself, as a frame puts what is clipped under all else in it.
        let mut written = Frame::new(renderer, size);
        match kept {
            None => draw_marks(&mut frame, view),
            Some(kept) => {
                if let Some(region) = Rectangle::with_size(size).intersection(&kept) {
                    written.with_clip(region, |frame| {
                        // It takes the frame for the whole view.
                        frame.translate(region.position() - Point::ORIGIN);
                        draw_marks(frame, view.centred_on(view.to_model(region.center(), size)));
                    });
                    if let Some(corners) = &corners {
                        cropping::cover_round(&mut written, kept, corners, tone(SHEET));
                        if !self.elevation.hides_frame
                            && let Some(shape) = &self.elevation.shape
                        {
                            let path = plan::outline(shape, view, size);
                            written.stroke(&path, dashed(FAINT));
                        }
                    }
                }
            }
        }
        // Where one part of a section that jogs meets the next.
        for across in self.elevation.joins() {
            let x = screen(across, 0.0).x;
            let line = Path::line(Point::new(x, 0.0), Point::new(x, size.height));
            frame.stroke(&line, dashed(FAINT));
        }
        if let Some(work) = &self.elevation.work {
            let within = self.elevation.built();
            work.draw_in_upright(&mut frame, &self.elevation.plane, within, view);
        }
        let side = self.elevation.side();
        match &self.draws {
            Some(Draws::Line(doc, tool)) => {
                for side in tool.preview(doc).windows(2) {
                    let [a, b] =
                        [side[0], side[1]].map(|(p, z)| screen(self.elevation.plane.across(p), z));
                    frame.stroke(&Path::line(a, b), stroke(ACCENT, 2.0));
                }
                if let Some(((at, z), shown)) = tool.readout(doc) {
                    let at = screen(self.elevation.plane.across(at), z);
                    plan::label(&mut frame, shown, Point::new(at.x, at.y - 22.0), ACCENT);
                }
            }
            Some(Draws::Sketch(sketch)) => plan::draw_sketch(&mut frame, sketch, view),
            Some(Draws::Plane(tool)) if tool.is_seen_from(&self.elevation.plane) => {
                if let Some(line) = tool.side_preview() {
                    let (a, b) = (line.start, line.end);
                    let path = Path::line(screen(a.x, a.y), screen(b.x, b.y));
                    frame.stroke(&path, stroke(ACCENT, 2.0));
                    if let Some(size) = tool.side_size() {
                        let at = screen(b.x, b.y);
                        label(&mut frame, size, Point::new(at.x, at.y - 22.0), ACCENT);
                    }
                }
            }
            Some(Draws::Edges(tool)) => {
                if let Some(side) = side {
                    let view = EdgeView::Upright(Some(side));
                    tool.draw(&mut frame, view, &self.elevation.linework, |q| {
                        let at = Point2::new(q[0], q[1]);
                        screen(self.elevation.plane.across(at), q[2])
                    });
                }
            }
            Some(Draws::Curtain(tool)) => {
                let shown = tool.preview();
                let line = |[a, b]: [Point2; 2]| Path::line(screen(a.x, a.y), screen(b.x, b.y));
                for part in &shown.grid {
                    let strength = match part.bar {
                        paramaxis_core::Bar::Mullion => 0.6,
                        paramaxis_core::Bar::Joint => 0.35,
                        paramaxis_core::Bar::Gone => 0.15,
                    };
                    frame.stroke(&line(part.ends), stroke(ACCENT.scale_alpha(strength), 1.0));
                }
                for [a, b] in shown.panels {
                    let (a, b) = (screen(a.x, a.y), screen(b.x, b.y));
                    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
                    let size = Size::new((a.x - b.x).abs(), (a.y - b.y).abs());
                    frame.fill_rectangle(Point::new(x, y), size, ACCENT.scale_alpha(0.25));
                }
                for ends in shown.lines {
                    frame.stroke(&line(ends), stroke(ACCENT, 2.5));
                }
                for (at, says) in shown.says {
                    plan::label(&mut frame, says, screen(at.x, at.y), ACCENT);
                }
            }
            Some(Draws::Trim(tool)) => {
                for prism in tool.preview().iter().flat_map(|s| &s.prisms) {
                    let across = prism.outline.iter();
                    let across = across.map(|p| self.elevation.plane.across(*p));
                    let low = across.clone().fold(f64::MAX, f64::min);
                    let high = across.fold(f64::MIN, f64::max);
                    let (a, b) = (screen(low, prism.high), screen(high, prism.low));
                    let path = Path::rectangle(a, Size::new(b.x - a.x, b.y - a.y));
                    frame.fill(&path, ACCENT.scale_alpha(0.15));
                    frame.stroke(&path, stroke(ACCENT, 1.2));
                }
            }
            Some(Draws::Text(tool)) => {
                for [a, b] in tool.preview().iter().flat_map(|s| &s.strokes) {
                    let [a, b] = [a, b].map(|(p, z)| screen(self.elevation.plane.across(*p), *z));
                    frame.stroke(&Path::line(a, b), stroke(ACCENT, 1.2));
                }
            }
            Some(Draws::Dimension(doc, tool)) => {
                if let Some(side) = side {
                    for (reference, line) in tool.side_picked(doc, self.model, side) {
                        let (mut a, mut b) = (
                            screen(line.start.x, line.start.y),
                            screen(line.end.x, line.end.y),
                        );
                        if reference.edge == Edge::Line {
                            // Levels and grids go right across.
                            match (a.x - b.x).abs() < (a.y - b.y).abs() {
                                true => (a.y, b.y) = (0.0, size.height),
                                false => (a.x, b.x) = (0.0, size.width),
                            }
                        }
                        frame.stroke(&Path::line(a, b), stroke(ACCENT, 3.0));
                    }
                    if let Some(shape) = tool.preview().filter(|_| tool.is_over(side)) {
                        let mark = Mark::Dimension(shape.clone());
                        mark.draw(&mut frame, view, self.elevation.scale, ACCENT);
                    }
                }
            }
            Some(Draws::Tag(doc, tool)) if tool.to.is_some() => {
                let onto = tool.on_side.filter(|(on, ..)| Some(*on) == side);
                if let (Some((on, id, _)), Some(to)) = (onto, tool.to)
                    && let Some(from) = doc.tag_at(to, PasteOn::Side(on))
                    && let Some(onto) = doc.side_anchor(on, id, self.model)
                {
                    let line = canvas::Path::line(screen(from.x, from.y), screen(onto.x, onto.y));
                    let pen = canvas::Stroke::default().with_color(plan::tone(ACCENT));
                    frame.stroke(&line, pen.with_width(1.5));
                }
            }
            Some(Draws::Tag(doc, tool)) => {
                if let Some((on, id, at)) = tool.on_side.filter(|(on, ..)| Some(*on) == side)
                    && let Some(tag) =
                        doc.side_tag(on, (id, at, tool.leader, tool.turn), None, self.model)
                {
                    Mark::new(doc, tag).draw(&mut frame, view, self.elevation.scale, ACCENT);
                }
            }
            Some(Draws::Draft(tool)) if side.is_some() && tool.shows_on(side) => {
                for line in tool.picked_edges() {
                    let [a, b] = [line.start, line.end].map(|p| screen(p.x, p.y));
                    frame.stroke(&Path::line(a, b), stroke(ACCENT, 3.0));
                }
                if let Some(drawn) = tool.preview() {
                    let mark = Mark::Drawn(Category::DetailLines, drawn.clone());
                    mark.draw(&mut frame, view, self.elevation.scale, ACCENT);
                }
                if let Some((at, shown)) = tool.readout() {
                    let at = screen(at.x, at.y);
                    plan::label(&mut frame, shown, Point::new(at.x, at.y - 22.0), ACCENT);
                }
            }
            Some(Draws::Paste(tool)) => {
                if let Some(side) = side {
                    tool.draw(&mut frame, view, PasteOn::Side(side), self.elevation.scale);
                }
            }
            Some(Draws::Modify(doc, tool)) => {
                plan::draw_modify_on(&mut frame, tool, side, (doc, view, self.elevation.scale));
            }
            Some(Draws::Note(doc, tool)) if side.is_some() && tool.side() == side => {
                if let Some(note) = crate::notes::preview(doc, tool) {
                    let mark = Mark::Note(note);
                    mark.draw(&mut frame, view, self.elevation.scale, ACCENT);
                }
            }
            _ => {}
        }
        if let Some((_, shape)) = self.note() {
            notes::draw_holds(
                &mut frame,
                shape,
                self.elevation.scale,
                view,
                state.note.as_ref(),
            );
        }
        if let Some(tool) = self.tool
            && let Some(at) = tool.at()
        {
            let name = if tool.typed().is_empty() {
                "New level".into()
            } else {
                format!("{}|", tool.typed())
            };
            let names = LevelNames {
                name: &name,
                bubbles: [false, true],
                elbows: [0.0; 2],
            };
            draw_level(&mut frame, names, at, screen(0.0, at).y, ACCENT);
        }
        let mut over = Frame::new(renderer, size);
        if let Some(held) = state.held.as_ref().filter(|h| h.has_moved) {
            let by = self.moved(held, state, size);
            self.draw_held(&mut over, held, by, view);
        }
        if let Some((start, _)) = state.press
            && let Some(end) = cursor.position_from(bounds.position())
            && start.distance(end) >= plan::BOX_THRESHOLD
        {
            plan::draw_box(&mut over, start, end);
        }
        if let Some((_, edges)) = self.callout_on_screen(size) {
            let near = cursor.position_in(bounds);
            let near = near.and_then(|at| cropping::nearest(edges, at, size));
            callouts::draw_chosen(&mut over, edges, state.callout.map(|c| c.0).or(near));
        }
        if let Some(edges) = self.frame_on_screen(size) {
            let near = cursor.position_in(bounds);
            let near = state.edge.or(near.and_then(|at| self.edge_at(at, size)));
            let colors = (tone(ACCENT), tone(SHEET));
            match &corners {
                Some(corners) => cropping::draw_corners(&mut over, corners, colors, near),
                None => cropping::draw_handles(&mut over, edges, colors, near),
            }
        }
        vec![
            frame.into_geometry(),
            written.into_geometry(),
            over.into_geometry(),
        ]
    }

    fn mouse_interaction(
        &self,
        state: &State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        let Some(at) = cursor.position_in(bounds) else {
            return mouse::Interaction::default();
        };
        let is_moving = state.held.as_ref().is_some_and(|h| h.has_moved);
        if state.pan.is_some() || state.edge.is_some() || state.callout.is_some() || is_moving {
            mouse::Interaction::Grabbing
        } else if self.edge_at(at, bounds.size()).is_some()
            || self.callout_edge_at(at, bounds.size()).is_some()
        {
            mouse::Interaction::Grab
        } else if self.tool.is_some() || self.draws.is_some() {
            mouse::Interaction::Crosshair
        } else if self.picking
            && (self.level_under(at, bounds.size()).is_some()
                || self.name_under(at, bounds.size()).is_some())
        {
            mouse::Interaction::ResizingVertically
        } else {
            mouse::Interaction::default()
        }
    }
}

impl Overlay<'_> {
    fn color_of(&self, id: ElementId) -> iced::Color {
        if self.selected.contains(&id) {
            ACCENT
        } else {
            FAINT
        }
    }
}

/// Whether the one thing that is looked for has been found.
fn only_gone(only: Option<ElementId>, rest: &BTreeMap<ElementId, SideBox>) -> bool {
    only.is_some_and(|id| !rest.contains_key(&id))
}

fn boxes_moving(
    boxes: &BTreeMap<ElementId, SideBox>,
    moving: impl Fn(&ElementId) -> bool,
) -> usize {
    boxes.keys().filter(|id| moving(id)).count()
}

/// A distance that was typed, if it is one.
pub fn typed(text: &str) -> Option<f64> {
    use paramaxis_core::{DataType, Value};
    match crate::properties::parse(DataType::Length, text) {
        Some(Value::Length(length)) if length.is_finite() && length > 0.0 => Some(length),
        _ => None,
    }
}

/// How much of the view something drawn on it takes up.
/// Whether a box is inside another, or only touches it if that is enough.
pub fn is_within([p, q]: &SideBox, [low, high]: SideBox, touching: bool) -> bool {
    match touching {
        true => p.x <= high.x && q.x >= low.x && p.y <= high.y && q.y >= low.y,
        false => p.x >= low.x && q.x <= high.x && p.y >= low.y && q.y <= high.y,
    }
}

/// How large a view is taken to be until it has been shown.
const UNSEEN: Size = Size::new(800.0, 600.0);

/// What is seen of a drafting view with nothing on it, in millimetres on paper.
const BLANK: [[f64; 2]; 2] = [[0.0, 0.0], [180.0, 120.0]];

pub fn mark_box(mark: &Mark) -> Option<SideBox> {
    let drawn = match mark {
        Mark::Drawn(_, drawn) => drawn,
        Mark::Note(note) => return Some([note.note.at; 2]),
        Mark::Tag { at, .. } => return Some([*at; 2]),
        Mark::Dimension(shape) => {
            // Read from left to right, or upwards.
            return Some([*shape.points.first()?, *shape.points.last()?]);
        }
    };
    let region = drawn.region.iter().flat_map(|r| &r.loops).flatten();
    let fills = drawn.fills.iter().flat_map(|(outline, _)| outline);
    let lines = drawn.lines.iter().flat_map(|(points, _)| points);
    let edges = drawn.edges.iter().flat_map(|e| &e.points);
    let written = drawn.note.iter().map(|n| &n.note.at);
    let written = written.chain(drawn.label.iter().map(|(at, _)| at));
    let mut points = region.chain(fills).chain(lines).chain(edges).chain(written);
    let first = *points.next()?;
    Some(points.fold([first, first], |[a, b], p| {
        [
            Point2::new(a.x.min(p.x), a.y.min(p.y)),
            Point2::new(b.x.max(p.x), b.y.max(p.y)),
        ]
    }))
}

/// A level right across a view, with its names.
fn draw_level(frame: &mut Frame, names: LevelNames<'_>, at: f64, y: f32, color: iced::Color) {
    let width = frame.width();
    let mut ends = [0.0, width];
    for side in (0..2).filter(|side| names.bubbles[*side]) {
        let name = names.at(side, at, y, width);
        if let Some(corners) = name.elbow {
            ends[side] = corners[0].x;
            let elbow = Path::new(|path| {
                path.move_to(corners[0]);
                corners[1..].iter().for_each(|p| path.line_to(*p));
            });
            frame.stroke(&elbow, stroke(color, 1.2));
        }
        label(frame, name.shown, name.centre, color);
    }
    let line = Path::line(Point::new(ends[0], y), Point::new(ends[1], y));
    frame.stroke(&line, dashed(color));
}
