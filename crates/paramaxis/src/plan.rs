//! Floor plan view: pan, zoom, pick, and draw.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};

use iced::widget::canvas::{self, Frame, LineDash, LineJoin, Path, Stroke, Text};
use iced::widget::{shader, stack};
use iced::{
    Color, Element, Event, Fill, Point, Rectangle, Renderer, Size, Theme, alignment, keyboard,
    mouse,
};
use paramaxis_core::{
    Annotation, BuildingModel, CLOUD_SLICE, Category, CategoryKind, ColorFill, ColorKey,
    ComponentShape, Dashes, DetailLevel, DimensionShape, Document, Drawn, EdgeLine, EdgeView,
    ElementId, Enclosure, GridName, Hatch, ImportedPath, ImportedText, Laid, Lettering, Line2,
    Loop, NoteShape, PasteOn, Patterns, Pens, Place, Placed, PlacedDrawing, Point2, Reference,
    RoomShape, RoomSpace, Side, Sizes, TagEnd, TagLine, ViewKind, VisualStyle, WallShape,
};
use paramaxis_tools::{
    CEILING_CUT, CUT_HEIGHT, Gauge, HoleTool, LayerShape, LineKind, LineTool, ModifyTool,
    OpeningPart, OpeningTool, PlanLine, PlanOpening, PlanSlab, PlanWall, Pointer, Sketch, Snap,
    SnapKind, WallTool, can_tag, ceilings_on, components_on, faces_at, layer_shapes_on, layers_on,
    lines_on, model_lines_on, pick_all, slabs_on, tag_place, walls_on, with_symbols,
};

use crate::callouts::{self, Callout};
use crate::cropping;
use crate::drawing::{
    Align, Drawing, Item, MEDIUM, Pen, TEXT, THICK, THIN, circle, has_room, is_round, on_paper, p,
};
use crate::linework::{Linework, beside, closed, sides};
use crate::menu::Drag;
use crate::notes;
use crate::plan_shadows::{Cast, Over};
use crate::settings::Selecting;
use crate::tool::Tool;
use crate::underlay::Under;
use crate::walk::{Hold, Trail};

/// How near the pointer must be to pick or snap, in pixels.
pub const REACH: f32 = 10.0;
/// Clicks closer together than this are one double click.
pub const DOUBLE_CLICK: Duration = Duration::from_millis(400);
/// How far the pointer must be dragged to make a box, in pixels.
pub const BOX_THRESHOLD: f32 = 5.0;
pub const SHEET: Color = Color::WHITE;
/// Lines that fill something in. They are thin, so they are dark enough to be
/// seen on brick.
pub const HATCH: Color = Color::from_rgb(0.18, 0.18, 0.21);
pub const CUT_FILL: Color = Color::from_rgb(0.82, 0.83, 0.85);
pub const INK: Color = Color::from_rgb(0.1, 0.1, 0.12);
pub const FAINT: Color = Color::from_rgb(0.5, 0.5, 0.55);
/// Points from a scanner.
const SCAN: Color = Color::from_rgb(0.45, 0.36, 0.62);
pub const ACCENT: Color = Color::from_rgb(0.13, 0.42, 0.93);
/// Reference planes.
pub const REFERENCE: Color = Color::from_rgb(0.12, 0.55, 0.3);
pub const SCOPE: Color = Color::from_rgb(0.55, 0.3, 0.6);
const SEPARATOR: Color = Color::from_rgb(0.1, 0.6, 0.35);
/// What a view hides, while it is being revealed.
const HIDDEN: Color = Color::from_rgb(0.8, 0.1, 0.55);
const BOUNDARY: Color = Color::from_rgb(0.45, 0.2, 0.65);
const PROPERTY: Color = Color::from_rgb(0.75, 0.15, 0.1);
const TRAVEL: Color = Color::from_rgb(0.05, 0.45, 0.75);
const FAULT: Color = Color::from_rgb(0.95, 0.5, 0.0);
const SNAP: Color = Color::from_rgb(0.85, 0.2, 0.55);

#[derive(Debug, Clone)]
pub enum Message {
    ViewChanged(Transform),
    /// What is under the pointer now, best match first.
    Hovered(Vec<ElementId>),
    Pointer(Pointer),
    /// A click, with the view it was made in.
    Clicked(Pointer, Transform, Choice),
    /// A box was dragged. From the right, it also catches what it only touches.
    Boxed {
        from: Point2,
        to: Point2,
        crossing: bool,
        choice: Choice,
    },
    /// A right click on something, and where in the window.
    Menu(Option<ElementId>, Point),
    /// A callout was chosen by its outline, or none, as nothing else was there.
    Callout(Option<ElementId>),
    /// A right click on the outline of one, and where in the window.
    CalloutMenu(ElementId, Point),
    /// One is being dragged, in a view.
    CalloutTo(ElementId, [Point2; 2], Transform),
    /// It was let go.
    CalloutMoved,
    /// Something of a walkthrough was clicked, or dragged to a place.
    Walk(ElementId, Hold, Option<Point2>),
    /// A double click on the way one goes, at a picture.
    WalkSplit(ElementId, f64),
    /// A double click on what stands for another view.
    Opened(ElementId),
    /// Something was taken hold of, in a view, and is being dragged.
    Grabbed(ElementId, Pointer, Transform),
    Dropped(Pointer),
    /// An edge of the crop is being dragged, in a view.
    CropTo(cropping::Cut, Transform),
    /// It was let go.
    Cropped,
    /// The number of a distance was clicked, and where on the plan it is.
    Gauge(Box<Gauge>, Point),
    /// The padlock of a length in a dimension was clicked, or its mark for
    /// equal spacing.
    Lock(ElementId, [Reference; 2], bool),
    Equal(ElementId, bool),
    /// The pin of something that is held where it is was clicked.
    Unpin(ElementId),
    /// The number of the array that is selected was clicked, and where on the
    /// plan it is.
    Count(usize, Point),
    /// Part of a section, or a jog in it, was dragged to a place, with what to
    /// round distances to.
    Jogged(ElementId, usize, Point2, f64),
    /// Part of a note or a cloud was dragged, which makes it this.
    NoteTo(ElementId, crate::notes::Reshaped),
    /// The end of a grid or reference plane was dragged to a place.
    Stretched(ElementId, usize, Point2),
    /// A corner of a grid was dragged to a place.
    Cornered(ElementId, usize, Point2),
    /// The name at an end of a grid is to show, or not.
    Bubble(ElementId, usize, bool),
    /// The name at an end of a grid was dragged so far to its left on paper.
    Elbow(ElementId, usize, f64),
    /// A distance is to be kept as a dimension.
    KeepGauge(Box<Gauge>),
    /// What is being typed for a distance, and that it is finished.
    Retyped(String),
    RetypeDone,
}

/// What is being typed anew.
#[derive(Debug, Clone)]
pub enum Typing {
    Distance(Box<Gauge>),
    /// How many there are in the array that is selected.
    Count,
}

/// A number being typed anew.
#[derive(Debug, Clone)]
pub struct Retype {
    pub view: ElementId,
    pub what: Typing,
    pub typed: String,
    /// Where on the plan it is written.
    at: Point,
}

impl Retype {
    pub fn new(view: ElementId, gauge: Gauge, at: Point) -> Self {
        let length = (gauge.length() * 10.0).round() / 10.0;
        Self {
            view,
            what: Typing::Distance(gauge.into()),
            typed: length.to_string(),
            at,
        }
    }

    pub fn count(view: ElementId, count: usize, at: Point) -> Self {
        Self {
            view,
            what: Typing::Count,
            typed: count.to_string(),
            at,
        }
    }
}

/// How far the number of a distance, and the mark that keeps it, reach.
const NUMBER: Size = Size::new(26.0, 10.0);
const KEEP: f32 = 18.0;

/// What a pick does to the selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Replace,
    Add,
    Remove,
}

impl From<keyboard::Modifiers> for Choice {
    fn from(modifiers: keyboard::Modifiers) -> Self {
        // On a Mac, Ctrl with a click means the right button, so Cmd adds too.
        if modifiers.control() || modifiers.command() {
            Self::Add
        } else if modifiers.shift() {
            Self::Remove
        } else {
            Self::Replace
        }
    }
}

/// Maps the model to the screen: the point at the centre, and the scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    centre: Point2,
    /// Millimetres per pixel.
    scale: f64,
}

impl Transform {
    pub fn fit(points: &[Point2], size: Size) -> Self {
        let points = || points.iter().copied();
        let fold = |pick: fn(Point2) -> f64| {
            points()
                .map(pick)
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
                    (a.min(v), b.max(v))
                })
        };
        // An empty plan shows 15 m around the origin.
        let ((x0, x1), (y0, y1)) = if points().next().is_none() {
            ((-7500.0, 7500.0), (-5000.0, 5000.0))
        } else {
            (fold(|p| p.x), fold(|p| p.y))
        };
        let wide = (x1 - x0) / f64::from(size.width.max(1.0));
        let high = (y1 - y0) / f64::from(size.height.max(1.0));
        Self {
            centre: Point2::new((x0 + x1) / 2.0, (y0 + y1) / 2.0),
            scale: (wide.max(high) * 1.15).clamp(0.1, 10_000.0),
        }
    }

    /// The same, but with each pixel at least so many millimetres.
    pub fn at_least(self, scale: f64) -> Self {
        Self {
            scale: self.scale.max(scale),
            ..self
        }
    }

    pub fn to_screen(self, p: Point2, size: Size) -> Point {
        Point::new(
            ((p.x - self.centre.x) / self.scale) as f32 + size.width / 2.0,
            ((self.centre.y - p.y) / self.scale) as f32 + size.height / 2.0,
        )
    }

    pub fn to_model(self, p: Point, size: Size) -> Point2 {
        Point2::new(
            self.centre.x + f64::from(p.x - size.width / 2.0) * self.scale,
            self.centre.y - f64::from(p.y - size.height / 2.0) * self.scale,
        )
    }

    pub fn centred_on(self, centre: Point2) -> Self {
        Self { centre, ..self }
    }

    /// What is in the middle.
    pub fn centre(self) -> Point2 {
        self.centre
    }

    /// Millimetres per pixel.
    pub fn scale(self) -> f64 {
        self.scale
    }

    /// Slides by a pointer movement.
    pub fn panned(mut self, moved: iced::Vector) -> Self {
        self.centre.x -= f64::from(moved.x) * self.scale;
        self.centre.y += f64::from(moved.y) * self.scale;
        self
    }

    /// Zooms by a turn of the mouse wheel.
    pub fn scrolled(self, delta: mouse::ScrollDelta, at: Point, size: Size) -> Self {
        let steps = match delta {
            mouse::ScrollDelta::Lines { y, .. } => y,
            mouse::ScrollDelta::Pixels { y, .. } => y / 50.0,
        };
        self.zoomed(0.88f64.powf(f64::from(steps)), at, size)
    }

    /// With so many times as much in it.
    pub fn widened(self, by: f64) -> Self {
        Self {
            scale: self.scale * by,
            ..self
        }
    }

    /// Changes the scale, holding the point under the pointer still.
    fn zoomed(self, factor: f64, at: Point, size: Size) -> Self {
        let scale = (self.scale * factor).clamp(0.1, 10_000.0);
        let held = self.to_model(at, size);
        let k = scale / self.scale;
        Self {
            centre: Point2::new(
                held.x + (self.centre.x - held.x) * k,
                held.y + (self.centre.y - held.y) * k,
            ),
            scale,
        }
    }
}

pub struct Plan {
    pub walls: Vec<PlanWall>,
    /// Where the layers of walls meet, at scales large enough to show it.
    pub layers: Vec<(ElementId, Line2)>,
    /// The same layers as shapes, where a material says how they look.
    pub layer_shapes: Vec<LayerShape>,
    patterns: Patterns,
    /// What the faces of floors and ceilings are patterned with.
    faces: BTreeMap<ElementId, Laid>,
    pub slabs: Vec<PlanSlab>,
    pub lines: Vec<PlanLine>,
    drawings: Vec<PlacedDrawing>,
    /// What scanners measured near where the plan is cut.
    clouds: Vec<(ElementId, Vec<Point2>)>,
    pub rooms: Vec<RoomShape>,
    pub kind: ViewKind,
    id: ElementId,
    /// Colours for rooms or areas, by number, and what each stands for.
    colors: BTreeMap<ElementId, usize>,
    key: ColorKey,
    marks: Vec<(ElementId, Mark)>,
    /// Colours of the systems that runs are in.
    tints: HashMap<ElementId, Color>,
    /// The way wires go between what each circuit feeds.
    wires: Vec<Vec<Point2>>,
    /// How things are drawn, where that is not the usual way.
    looks: HashMap<ElementId, Ink>,
    /// How parts of things are drawn that are of subcategories drawn other
    /// than as usual.
    parts: HashMap<(ElementId, OpeningPart), Ink>,
    /// Edges that are drawn in a way of their own, and what draws them.
    pub linework: Linework,
    /// Opposite corners of the only part to show.
    pub crop: Option<[Point2; 2]>,
    /// Whether its edges are left out.
    pub hides_crop: bool,
    /// The outline inside the crop, if it is not simply a rectangle.
    pub shape: Option<Loop>,
    /// Parts that other views show larger, and the names of those.
    pub callouts: Vec<Callout>,
    /// Where the survey point is, if the project has one.
    pub survey: Option<Point2>,
    /// The one of them that was clicked.
    pub chosen: Option<ElementId>,
    /// Another level, drawn faintly under this one.
    pub under: Option<Under>,
    /// Colours of what is built, if the view shows them.
    shades: HashMap<ElementId, Color>,
    style: VisualStyle,
    /// Whether walls that meet keep a line between them.
    joins_shown: bool,
    /// The middles of pipes and conduits that are shown as no more than a line.
    thin: HashMap<ElementId, Line2>,
    pub detail: DetailLevel,
    /// What makes its shadows, if it has any and they have been worked out.
    pub cast: Option<Cast>,
    /// Out of sight for now.
    pub temporary: BTreeSet<ElementId>,
    /// Show what is hidden too, so that it can be shown again.
    pub reveal: bool,
    /// How large it was when last drawn.
    pub seen: Cell<Size>,
    /// What clicks do not pick.
    pub skip: Arc<BTreeSet<ElementId>>,
    pub selecting: Selecting,
    /// What distances beside what is selected go to.
    pub measures: paramaxis_tools::Measures,
    /// What lines are drawn on, if that is to be seen.
    pub work: Option<crate::work_plane::Shown>,
    /// How many times smaller than life it is when printed.
    pub scale: u32,
    /// `None` until the user moves the view, which keeps everything in sight.
    view: Option<Transform>,
    /// What is under the pointer, and which of them Tab has reached.
    candidates: Vec<ElementId>,
    cycle: usize,
    drawing: canvas::Cache,
}

/// How something looks that is cut through, dimmed for a dark canvas, as pale
/// lines go over it.
pub fn cut_color(coat: paramaxis_core::Coat, dark: bool) -> Color {
    let dim = if dark { 0.55 } else { 1.0 };
    let c = coat.color;
    let [r, g, b] = [c.r, c.g, c.b].map(|v| f32::from(v) / 255.0 * dim);
    Color::from_rgb(r, g, b)
}

impl Plan {
    /// How some things that are written on it look.
    pub fn marks_of(&self, ids: &BTreeSet<ElementId>) -> impl Iterator<Item = (ElementId, &Mark)> {
        let marks = self.marks.iter().filter(|(id, _)| ids.contains(id));
        marks.map(|(id, mark)| (*id, mark))
    }

    /// `None` if the view has gone.
    pub fn new(doc: &Document, model: &BuildingModel, view: ElementId) -> Option<Self> {
        let mut plan = Self {
            walls: vec![],
            layers: vec![],
            layer_shapes: vec![],
            patterns: Patterns::default(),
            faces: BTreeMap::new(),
            slabs: vec![],
            lines: vec![],
            drawings: vec![],
            clouds: vec![],
            rooms: vec![],
            kind: doc.view_kind(view).ok()?,
            id: view,
            colors: BTreeMap::new(),
            key: ColorKey::default(),
            marks: vec![],
            tints: HashMap::new(),
            wires: vec![],
            looks: HashMap::new(),
            parts: HashMap::new(),
            linework: Linework::default(),
            crop: None,
            hides_crop: false,
            shape: None,
            callouts: vec![],
            survey: None,
            chosen: None,
            under: None,
            shades: HashMap::new(),
            style: VisualStyle::default(),
            joins_shown: false,
            thin: HashMap::new(),
            detail: DetailLevel::Coarse,
            cast: None,
            temporary: BTreeSet::new(),
            reveal: false,
            seen: Cell::new(Size::new(800.0, 600.0)),
            skip: Arc::default(),
            selecting: Selecting::default(),
            measures: paramaxis_tools::Measures::default(),
            work: None,
            scale: 100,
            view: None,
            candidates: vec![],
            cycle: 0,
            drawing: canvas::Cache::new(),
        };
        plan.refresh(doc, model);
        Some(plan)
    }

    pub fn level(&self) -> ElementId {
        self.kind.level()
    }

    pub fn id(&self) -> ElementId {
        self.id
    }

    /// How high it is cut.
    pub fn cut_at(&self, doc: &Document) -> f64 {
        let usual = match self.kind.is_ceiling() {
            true => CEILING_CUT,
            false => CUT_HEIGHT,
        };
        let settings = doc.view_settings(self.id).ok();
        let cut = settings.and_then(|s| s.cut_height).unwrap_or(usual);
        doc.elevation(self.level()).unwrap_or_default() + cut
    }

    /// Where it is looked at.
    pub fn transform(&self, size: Size) -> Transform {
        self.seen.set(size);
        self.view.unwrap_or_else(|| self.fitted(size))
    }

    pub fn refresh(&mut self, doc: &Document, model: &BuildingModel) {
        self.cast = None;
        self.gather(doc, model);
        self.under = doc.underlay(self.id).map(|underlay| {
            let as_drawn = (self.scale, self.detail);
            Under::new(doc, model, underlay, as_drawn, &self.ids())
        });
        self.apply_look(doc, model);
        if let Some(under) = &mut self.under {
            under.all = [&self.walls[..], &under.walls].concat();
        }
    }

    /// Takes out what the view hides, and notes how to draw the rest.
    fn apply_look(&mut self, doc: &Document, model: &BuildingModel) {
        self.looks.clear();
        self.parts.clear();
        let Ok(look) = doc.look(self.id, model) else {
            return;
        };
        if look.is_plain() && self.temporary.is_empty() {
            return;
        }
        let pens = doc.pens(self.scale);
        let (reveal, looks, away) = (self.reveal, &mut self.looks, &self.temporary);
        let part_away = |id| doc.host_of_part(id).is_ok_and(|h| away.contains(&h));
        let mut shown = |id: ElementId| match look.of(id) {
            _ if away.contains(&id) || !away.is_empty() && part_away(id) => false,
            None if reveal => {
                looks.insert(id, HIDDEN.into());
                true
            }
            None => false,
            Some(graphics) => {
                if graphics != paramaxis_core::Graphics::default() {
                    let kind = doc.category(id).map_or(CategoryKind::Model, |c| c.kind());
                    looks.insert(id, Ink::new(graphics, &pens, kind));
                }
                true
            }
        };
        self.layers.retain(|(id, _)| shown(*id));
        self.layer_shapes.retain(|l| shown(l.id));
        self.walls.retain_mut(|w| {
            w.openings.retain(|o| shown(o.id));
            shown(w.id)
        });
        self.slabs.retain(|s| shown(s.id));
        self.lines.retain(|l| shown(l.id));
        self.drawings.retain(|d| shown(d.id));
        self.clouds.retain(|(id, _)| shown(*id));
        self.rooms.retain(|r| shown(r.id));
        self.marks.retain(|(id, _)| shown(*id));
        if let Some(under) = &mut self.under {
            under.keep(shown);
        }
        if look.has_parts() {
            self.look_at_parts(doc, &look, &pens);
        }
    }

    /// Notes how parts of things are drawn, as their subcategories are.
    fn look_at_parts(&mut self, doc: &Document, look: &paramaxis_core::Look, pens: &Pens) {
        let mut found: Vec<(ElementId, Category, OpeningPart, ElementId)> = vec![];
        for opening in self.walls.iter().flat_map(|w| &w.openings) {
            let (id, category) = (opening.id, opening.category);
            for part in OpeningPart::NAMED {
                let style = part.name().and_then(|name| doc.part_style(category, name));
                found.extend(style.map(|s| (id, category, part, s)));
            }
            for style in opening.own_parts.iter().flatten() {
                found.push((id, category, OpeningPart::Own(Some(*style)), *style));
            }
        }
        for slab in &self.slabs {
            let parts = slab.parts.iter().chain(&slab.ridge_parts).flatten();
            let parts = parts.map(|s| (slab.id, slab.category, OpeningPart::Own(Some(*s)), *s));
            found.extend(parts);
        }
        for (id, category, part, style) in found {
            let usual = look.of(id);
            if let Some(graphics) = look.of_part(id, Some(style)).filter(|g| Some(*g) != usual) {
                let ink = Ink::new(graphics, pens, category.kind());
                self.parts.insert((id, part), ink);
            }
        }
    }

    /// How a part of something is drawn, by what it stands for.
    pub fn part_ink(&self, id: ElementId, part: OpeningPart, ink: Color) -> (Ink, bool) {
        match self.parts.get(&(id, part)) {
            Some(own) => {
                let color = own.color.or(self.tints.get(&id).copied());
                let own = Ink {
                    color: color.or(Some(ink)),
                    ..*own
                };
                (own, true)
            }
            None => (self.ink(id, ink), false),
        }
    }

    /// The same for a part of a floor, a stair or anything from a family.
    fn slab_ink(&self, id: ElementId, part: Option<ElementId>, ink: Color) -> Ink {
        self.part_ink(id, OpeningPart::Own(part), ink).0
    }

    /// What tools snap to. Those that change or fill walls only want its own.
    pub fn walls_to_snap(&self, only_own: bool) -> &[PlanWall] {
        let under = self.under.as_ref().filter(|_| !only_own);
        under.map_or(&self.walls, |u| &u.all)
    }

    /// What to fill a cut or uncut wall with, usually `fill`.
    fn wall_fill(&self, cut: bool, fill: Color) -> Option<Color> {
        match self.style {
            VisualStyle::Wireframe => None,
            VisualStyle::HiddenLine => Some(fill),
            _ if cut => Some(CUT_WALL),
            _ => Some(LOW_WALL),
        }
    }

    /// A fill as it is on the screen. Colours of things are only dimmed for a
    /// dark canvas, as pale lines go over them.
    fn shade(&self, fill: Color) -> Color {
        match self.style.is_colored() && is_dark() {
            true => {
                let [r, g, b] = [fill.r, fill.g, fill.b].map(|v| v * 0.42);
                Color::from_rgb(r, g, b)
            }
            false => tone(fill),
        }
    }

    fn fill_of(&self, slab: &PlanSlab) -> Option<Color> {
        match self.style {
            VisualStyle::Wireframe => None,
            VisualStyle::HiddenLine => solid_fill(slab.category),
            // The colours of rooms would be lost under that of the floor.
            _ if slab.category.is_slab() && !self.colors.is_empty() => None,
            // These are looked through.
            _ if slab.category.is_run() || slab.category == Category::Mass => None,
            _ => self.shades.get(&slab.id).copied(),
        }
    }

    /// The colour to draw something in, usually `ink`.
    fn ink(&self, id: ElementId, ink: Color) -> Ink {
        let own = self.looks.get(&id).copied().unwrap_or_default();
        let color = own.color.or(self.tints.get(&id).copied());
        Ink {
            color: color.or(Some(ink)),
            ..own
        }
    }

    /// Takes up the pen for something on paper, and gives its colour.
    fn take_pen(&self, d: &mut Drawing, id: ElementId, is_cut: bool) -> Color {
        let own = self.looks.get(&id).copied().unwrap_or_default();
        d.pen = match is_cut {
            true => own.cut,
            false => own.pen,
        };
        self.ink(id, INK).color()
    }

    /// Draws a line on paper, with each part of it in its own way.
    fn relined(&self, d: &mut Drawing, id: ElementId, points: &[Point2], width: f64) {
        let usual = self.take_pen(d, id, false);
        let pen = d.pen;
        let scale = f64::from(self.scale);
        for (own, run) in self.linework.runs(id, points) {
            d.pen = own.map_or(pen, |own| own.pen);
            let ink = own.map_or(usual, |own| own.color());
            let run = run.iter().map(|q| p(q.x / scale, q.y / scale));
            d.line(run.collect(), width, ink);
        }
        d.pen = pen;
    }

    /// The parts of a wall's outline that are drawn in a way of their own.
    fn own_edges(&self, wall: &PlanWall) -> Vec<(Ink, Vec<Point2>)> {
        if !self.linework.is_on(wall.id) {
            return vec![];
        }
        let runs = wall.outlines.iter();
        let runs = runs.flat_map(|o| self.linework.runs(wall.id, &closed(o)));
        runs.filter_map(|(own, run)| Some((own?, run))).collect()
    }

    /// The edge under the pointer that is not drawn as `line` already, with
    /// what it is part of. It goes on round curves.
    pub fn edge_at(
        &self,
        pointer: Pointer,
        line: EdgeLine,
    ) -> Option<(ElementId, Vec<[Place; 2]>)> {
        if !self.is_shown(pointer.at) {
            return None;
        }
        let walls: Vec<_> = self.walls.iter().filter(|w| !w.is_curtain).collect();
        // Between walls that meet, where the fill of one is over it.
        let is_over = |q: Point2, cut: bool| {
            let mut over = walls.iter().filter(|w| w.is_cut || !cut);
            over.any(|w| w.outlines.iter().any(|o| paramaxis_core::is_inside(o, q)))
        };
        let outlines = walls.iter().map(|w| {
            let lines = w.outlines.iter().flat_map(|o| sides(&closed(o)));
            (w.id, lines.collect::<Vec<_>>())
        });
        let mut all: Vec<_> = outlines.collect();
        let openings = self.walls.iter().flat_map(|w| &w.openings);
        all.extend(openings.filter(|o| o.is_cut).map(|o| {
            let lines = opening_lines(o);
            (o.id, lines.iter().flat_map(|l| sides(l)).collect())
        }));
        let layers = self.layers.iter();
        all.extend(layers.map(|(id, l)| (*id, sides(&l.points()))));
        let first_slab = all.len();
        let slabs = self.slabs.iter().rev();
        let slabs = slabs.filter(|s| !self.thin.contains_key(&s.id));
        all.extend(slabs.map(|s| {
            let loops = s.loops.iter().flat_map(|o| sides(&closed(o)));
            let ridges = s.ridges.iter().flat_map(|r| sides(&r.points()));
            (s.id, loops.chain(ridges).collect())
        }));
        self.linework.nearest(&all, pointer, line, |i, l| {
            // Doors, windows and layers are drawn over walls.
            let cut = match walls.get(i) {
                Some(wall) => wall.is_cut,
                None if i < first_slab => return false,
                None => true,
            };
            beside(l, pointer.at).iter().all(|q| is_over(*q, cut))
        })
    }

    fn scale_of(&self, doc: &Document) -> u32 {
        doc.view_scale(self.id).unwrap_or(100)
    }

    fn gather(&mut self, doc: &Document, model: &BuildingModel) {
        self.linework = Linework::new(doc, model, EdgeView::Plan(self.id), self.scale_of(doc));
        let settings = doc.view_settings(self.id);
        let parts = settings.is_ok_and(|s| !s.hidden.contains(&Category::Parts));
        // Shown in place of what they are part of.
        let divided = (parts && doc.has_parts())
            .then(|| model.hiding(doc, &BTreeSet::new(), &BTreeSet::new()).0);
        let model = divided.as_ref().unwrap_or(model);
        let level = self.level();
        let cut = doc.view_settings(self.id).ok().and_then(|s| s.cut_height);
        self.scale = self.scale_of(doc);
        self.crop = doc.crop(self.id);
        self.hides_crop = doc.hides_crop(self.id);
        self.shape = doc.crop_shape(self.id).cloned();
        let settings = doc.view_settings(self.id).ok();
        let details = settings.as_ref().map_or_else(
            || paramaxis_core::Details::all(DetailLevel::Coarse),
            |s| doc.details(s),
        );
        let detail = details.usual;
        self.detail = detail;
        self.joins_shown = settings.as_ref().is_some_and(|s| s.joins_shown);
        self.style = settings.map_or(VisualStyle::default(), |s| s.style);
        self.thin.clear();
        let thin = doc.thin_runs(level).into_iter();
        let thin = thin.filter(|(id, _)| {
            let category = doc.category(*id).unwrap_or(Category::Pipes);
            details.of(category) < DetailLevel::Fine
        });
        self.thin = thin.collect();
        self.shades.clear();
        if self.style.is_colored() {
            let elevation = doc.elevation(level).unwrap_or_default() + cut.unwrap_or(CUT_HEIGHT);
            let built = model.components().values();
            let built = built.filter_map(|c| {
                let seen = c.parts_at(details.of(c.category));
                let seen = seen.filter(|p| p.is_on_plan(elevation));
                let top = seen.max_by(|a, b| a.high.total_cmp(&b.high))?;
                Some((c.id, rgb(top.color)))
            });
            self.shades.extend(built);
            let slabs = model.slabs().keys().filter_map(|id| {
                let category = doc.category(doc.host_of_part(*id).unwrap_or(*id)).ok()?;
                Some((*id, slab_shade(category)?))
            });
            self.shades.extend(slabs);
        }
        let callouts = doc.callouts_in(self.id).into_iter();
        let callouts = callouts.map(|(id, part)| Callout::new(doc, Placed::Plan(id), id, part));
        self.callouts = callouts.collect();
        self.survey = doc.survey_point().map(|s| s.at);
        let marks = doc.annotations(self.id, model).into_iter();
        self.marks = marks.map(|(id, a)| (id, Mark::new(doc, a))).collect();
        // Regions go under whatever else is drawn.
        self.marks
            .sort_by_key(|(_, mark)| !matches!(mark, Mark::Drawn(Category::FilledRegions, _)));
        self.drawings = doc.drawings_on(level);
        let at = self.cut_at(doc);
        let scans = model.components().values();
        let scans = scans.filter_map(|c| Some((c.id, c.cloud.as_ref()?)));
        let slices = scans.map(|(id, cloud)| {
            let slice = cloud.between(at - CLOUD_SLICE, at + CLOUD_SLICE);
            (id, slice.collect())
        });
        self.clouds = slices.collect();
        let runs = model.components().values().filter(|c| c.category.is_run());
        let tint = |id| {
            let system = doc.system_of(id).and_then(|s| doc.system(s).ok())?;
            Some((id, rgb(system.color)))
        };
        self.tints = runs.filter_map(|c| tint(c.id)).collect();
        let ground = model.components().values();
        let ground =
            ground.filter(|c| matches!(c.category, Category::Topography | Category::Links));
        self.tints.extend(ground.map(|c| (c.id, FAINT)));
        let settings = doc.view_settings(self.id);
        let wired = settings.is_ok_and(|s| !s.hidden.contains(&Category::Wires));
        self.wires = match wired && !self.kind.is_ceiling() && self.kind.scheme().is_none() {
            true => doc
                .wires(level, model)
                .into_iter()
                .map(|(_, w)| w)
                .collect(),
            false => vec![],
        };
        self.hover(vec![]);
        self.drawing.clear();
        self.layers.clear();
        self.layer_shapes.clear();
        self.patterns = doc.patterns();
        self.faces.clear();
        if self.kind.is_ceiling() {
            let mut walls =
                walls_on(doc, model.walls(), level, cut.unwrap_or(CEILING_CUT)).unwrap_or_default();
            // Looking up, anything that stops below the cut is out of sight.
            walls.retain(|w| w.is_cut);
            self.walls = walls;
            self.slabs =
                ceilings_on(doc, model, level, cut.unwrap_or(CEILING_CUT)).unwrap_or_default();
            let faces = self.slabs.iter();
            let faces = faces.filter_map(|s| Some((s.id, doc.face_of(s.id, true)?)));
            self.faces = faces.collect();
            self.lines = lines_on(doc, level, None);
            let kept = [Category::Grids, Category::ReferencePlanes];
            self.lines.retain(|l| kept.contains(&l.category));
            return;
        }
        self.walls =
            walls_on(doc, model.walls(), level, cut.unwrap_or(CUT_HEIGHT)).unwrap_or_default();
        let walls = std::mem::take(&mut self.walls);
        let at = cut.unwrap_or(CUT_HEIGHT);
        self.walls = with_symbols(doc, model, walls, level, at, &details);
        if details.of(Category::Walls) >= DetailLevel::Medium {
            let cut = cut.unwrap_or(CUT_HEIGHT);
            self.layers = layers_on(doc, model.walls(), &self.walls, level, cut);
            self.layer_shapes = layer_shapes_on(doc, model.walls(), &self.walls, level, cut);
        }
        // Parts that touch would otherwise look like one.
        let parts = self.walls.iter().filter(|w| w.is_cut);
        let parts = parts.filter(|w| model.walls().get(&w.id).is_some_and(|s| s.is_part()));
        let edges = parts.flat_map(|w| {
            let outlines = w.outlines.iter();
            outlines.flat_map(|o| {
                let next = o.iter().cycle().skip(1);
                let edges = o.iter().zip(next).map(|(a, b)| Line2::new(*a, *b));
                edges.map(|e| (w.id, e))
            })
        });
        self.layers.extend(edges);
        self.slabs = slabs_on(doc, model, level, cut.unwrap_or(CUT_HEIGHT)).unwrap_or_default();
        let faces = self.slabs.iter().filter(|s| s.category == Category::Floors);
        let faces = faces.filter_map(|s| Some((s.id, doc.face_of(s.id, false)?)));
        self.faces = faces.collect();
        let placed = components_on(doc, model, level, cut.unwrap_or(CUT_HEIGHT), &details);
        self.slabs.extend(placed.unwrap_or_default());
        let scheme = self.kind.scheme();
        self.lines = lines_on(doc, level, scheme);
        let paper = f64::from(self.scale);
        for mark in self.lines.iter_mut().filter(|l| l.is_mark) {
            mark.line.end = mark.line.at(ELEVATION_MARK * paper);
        }
        if scheme.is_none() {
            let cut = cut.unwrap_or(CUT_HEIGHT);
            self.lines.extend(model_lines_on(doc, model, level, cut));
        }
        self.rooms = model.rooms_shown(level, scheme, self.cut_at(doc));
        if scheme.is_some() {
            // Floors would only be mistaken for boundaries.
            self.slabs.clear();
        }
        self.key = doc.color_key(self.id, self.rooms.iter(), model);
        self.colors = (self.key.fills.iter().enumerate())
            .flat_map(|(i, fill)| fill.ids.iter().map(move |id| (*id, i)))
            .collect();
    }

    /// Everything in sight.
    pub fn ids(&self) -> BTreeSet<ElementId> {
        let walls = self.walls.iter();
        let built = walls.flat_map(|w| w.openings.iter().map(|o| o.id).chain([w.id]));
        let built = built.chain(self.slabs.iter().map(|s| s.id));
        let drawn = self.lines.iter().map(|l| l.id);
        let drawn = drawn.chain(self.drawings.iter().map(|d| d.id));
        let drawn = drawn.chain(self.clouds.iter().map(|(id, _)| *id));
        let named = self.rooms.iter().map(|r| r.id);
        let named = named.chain(self.marks.iter().map(|(id, _)| *id));
        built.chain(drawn).chain(named).collect()
    }

    pub fn shows(&self, id: ElementId) -> bool {
        self.walls.iter().any(|w| w.id == id)
            || self.slabs.iter().any(|s| s.id == id)
            || self.lines.iter().any(|l| l.id == id)
            || self.drawings.iter().any(|d| d.id == id)
            || self.clouds.iter().any(|(cloud, _)| *cloud == id)
            || self.rooms.iter().any(|r| r.id == id)
            || self.marks.iter().any(|(mark, _)| *mark == id)
    }

    /// Distances from something to what is either side of it, and those in
    /// dimensions that measure to it. `clear` is how far to keep from a wall.
    pub fn gauges(&self, doc: &Document, id: ElementId, clear: f64) -> Vec<Gauge> {
        let mut found = paramaxis_tools::gauges(doc, &self.walls, id, clear, self.measures);
        for (mark, shape) in &self.marks {
            if let Mark::Dimension(shape) = shape {
                found.extend(paramaxis_tools::gauges_in(doc, *mark, shape, id));
            }
        }
        // The same distance is shown once, as the dimension if there is one.
        let kept: Vec<_> = found
            .iter()
            .filter(|g| g.dimension.is_some())
            .filter_map(|g| g.references)
            .collect();
        found.retain(|g| {
            g.dimension.is_some() || g.references.is_none_or(|[a, b]| !kept.contains(&[a, b]))
        });
        found
    }

    /// Writing that a box takes in.
    pub fn marks_in(&self, doc: &Document, a: Point2, b: Point2) -> Vec<ElementId> {
        let within = |p: Point2| {
            p.x >= a.x.min(b.x) && p.x <= a.x.max(b.x) && p.y >= a.y.min(b.y) && p.y <= a.y.max(b.y)
        };
        let marks = self.marks.iter().map(|(id, _)| *id);
        let marks = marks.filter(|id| doc.anchor(*id).is_some_and(within));
        let whole = |d: &&PlacedDrawing| d.extent().into_iter().all(within);
        let drawings = self.drawings.iter().filter(whole);
        marks.chain(drawings.map(|d| d.id)).collect()
    }

    /// The first thing at a point that can have a tag, and where it would go.
    pub fn taggable(&self, doc: &Document, pointer: Pointer) -> Option<(ElementId, Point2)> {
        let mut under = self.under(pointer).into_iter();
        let target = under.find(|id| doc.category(*id).is_ok_and(can_tag))?;
        Some((target, self.tag_place(doc, target, pointer.at)))
    }

    /// All that a tag here could be about, each with where that would go.
    pub fn taggables(&self, doc: &Document) -> Vec<(ElementId, Point2)> {
        let clear = PAPER_TEXT * 2.0 * f64::from(self.scale);
        let mut all = BTreeMap::new();
        for wall in &self.walls {
            // On the inside, so that they stay clear of outside dimensions.
            let [outer, inner] = [0, 1].map(|i| wall.faces[i].at(wall.faces[i].length() / 2.0));
            for opening in &wall.openings {
                if opening.is_cut && opening.design.is_some() {
                    let at = self.tag_place(doc, opening.id, inner);
                    all.insert(opening.id, at);
                }
            }
            // Along it where there is the most room beside its doors and windows.
            let tagged = wall.openings.iter().filter(|o| all.contains_key(&o.id));
            let taken: Vec<_> = tagged.filter_map(|o| doc.anchor(o.id)).collect();
            let room = |part: f64| {
                let at = wall.faces[1].at(wall.faces[1].length() * part);
                let away = taken.iter().map(|p| Line2::new(*p, at).length());
                away.fold(clear * 5.0, f64::min)
            };
            let parts = [0.5, 0.35, 0.65, 0.2, 0.8].into_iter();
            let best = parts.reduce(|a, b| if room(b) > room(a) + 1.0 { b } else { a });
            let best = best.unwrap_or(0.5);
            let [outer, inner] = [outer, inner].map(|p| {
                let (x, y) = wall.faces[1].direction_at(0.0);
                let along = wall.faces[1].length() * (best - 0.5);
                match wall.faces[1].is_arc() {
                    true => p,
                    false => Point2::new(p.x + x * along, p.y + y * along),
                }
            });
            let thick = Line2::new(outer, inner).length();
            if thick > 1.0 {
                let by = clear / thick;
                let (x, y) = ((inner.x - outer.x) * by, (inner.y - outer.y) * by);
                all.insert(wall.id, Point2::new(inner.x + x, inner.y + y));
            }
        }
        let runs = self.thin.keys().copied();
        let others = self.slabs.iter().map(|s| s.id).chain(runs);
        for id in others {
            if all.contains_key(&id) || !doc.category(id).is_ok_and(can_tag) {
                continue;
            }
            let Some(middle) = doc.anchor(id) else {
                continue;
            };
            // Beside what is long and thin, above it or to its left.
            let at = match doc.plan_extent(id)[..] {
                [a, b] if Line2::new(a, b).length() > clear => {
                    let (x, y) = Line2::new(a, b).direction_at(0.0);
                    let back = x < -1e-6 || (x.abs() <= 1e-6 && y < 0.0);
                    let by = if back { -clear } else { clear };
                    Point2::new(middle.x - y * by, middle.y + x * by)
                }
                _ => middle,
            };
            all.insert(id, at);
        }
        all.into_iter()
            .filter(|(id, at)| {
                let is_there = doc.anchor(*id).is_none_or(|p| self.is_shown(p));
                self.is_shown(*at) && is_there
            })
            .collect()
    }

    pub fn tag_place(&self, doc: &Document, target: ElementId, towards: Point2) -> Point2 {
        let clear = PAPER_TEXT * 2.0 * f64::from(self.scale);
        tag_place(doc, &self.walls, target, towards, clear)
    }

    pub fn hover(&mut self, candidates: Vec<ElementId>) {
        self.candidates = candidates;
        self.cycle = 0;
    }

    /// What a click would pick.
    pub fn hovered(&self) -> Option<ElementId> {
        self.candidates.get(self.cycle).copied()
    }

    /// Moves on to the next thing under the pointer. Returns whether there is one.
    pub fn next_candidate(&mut self) -> bool {
        self.cycle = (self.cycle + 1) % self.candidates.len().max(1);
        self.candidates.len() > 1
    }

    /// Whether a place is not cut off.
    pub fn is_shown(&self, at: Point2) -> bool {
        let shape = self.shape.as_ref();
        self.crop.is_none_or(|c| is_in(at, c))
            && shape.is_none_or(|s| paramaxis_core::is_inside(s, at))
    }

    /// What is at a point, allowing for any steps made with Tab.
    pub fn pick(&self, pointer: Pointer) -> Option<ElementId> {
        let under = self.pickable(pointer);
        if under == self.candidates {
            return self.hovered();
        }
        under.first().copied()
    }

    /// The floor, ceiling, roof or soffit at a point, the newest first.
    pub fn slab_at(&self, at: Point2, but: Option<ElementId>) -> Option<ElementId> {
        let all = faces_at(&self.slabs, at).into_iter();
        let is_slab = |id: &ElementId| {
            let mut slabs = self.slabs.iter();
            slabs.any(|s| s.id == *id && s.category.is_slab())
        };
        all.filter(|id| self.is_shown(at) && Some(*id) != but)
            .find(is_slab)
    }

    /// All that a click there could select.
    fn pickable(&self, pointer: Pointer) -> Vec<ElementId> {
        let mut found = self.under(pointer);
        if self.selecting.faces && self.is_shown(pointer.at) {
            let faces = faces_at(&self.slabs, pointer.at);
            found.extend(
                faces
                    .into_iter()
                    .filter(|id| !found.contains(id))
                    .collect::<Vec<_>>(),
            );
        }
        if self.selecting.underlay
            && self.is_shown(pointer.at)
            && let Some(under) = &self.under
        {
            found.extend(under.at(pointer));
        }
        found.retain(|id| !self.skip.contains(id));
        found
    }

    fn under(&self, pointer: Pointer) -> Vec<ElementId> {
        if !self.is_shown(pointer.at) {
            return vec![];
        }
        let reach = pointer.reach / 2.0;
        let height = PAPER_TEXT * f64::from(self.scale);
        let marks = self.marks.iter().rev();
        let marks = marks.filter(|(_, m)| m.is_at(pointer.at, height, reach));
        let mut found: Vec<_> = marks.map(|(id, _)| *id).collect();
        let rest = pick_all(&self.walls, &self.slabs, &self.lines, pointer.at, reach);
        found.extend(rest);
        // Rooms are picked by their label, so that the space in them stays empty.
        let labelled = self.rooms.iter().filter(|r| {
            let (dx, dy) = (r.position.x - pointer.at.x, r.position.y - pointer.at.y);
            dx.abs() <= pointer.reach * 3.0 && dy.abs() <= pointer.reach * 2.0
        });
        found.extend(labelled.map(|r| r.id));
        // Last, as they are there to be drawn over.
        let drawings = self.drawings.iter();
        let drawings = drawings.filter(|d| !d.lines_near(pointer.at, reach).is_empty());
        found.extend(drawings.map(|d| d.id));
        let near =
            |p: &Point2| (p.x - pointer.at.x).abs() <= reach && (p.y - pointer.at.y).abs() <= reach;
        let clouds = self.clouds.iter().filter(|(_, c)| c.iter().any(near));
        found.extend(clouds.map(|(id, _)| *id));
        found
    }

    /// Opposite corners of what is built here, with a little room round it.
    pub fn built(&self) -> [Point2; 2] {
        let walls = self.walls.iter().flat_map(|w| w.faces);
        let walls = walls.flat_map(|f| f.points());
        let slabs = self.slabs.iter().flat_map(|s| &s.loops).flatten().copied();
        let lines = self
            .lines
            .iter()
            .flat_map(|l| [l.line].into_iter().chain(l.more.iter().copied()));
        let lines = lines.flat_map(|l| [l.start, l.end]);
        let all = walls.chain(slabs).chain(lines);
        let corners = all.fold(None, |found: Option<[Point2; 2]>, p| {
            let [a, b] = found.unwrap_or([p, p]);
            Some([
                Point2::new(a.x.min(p.x), a.y.min(p.y)),
                Point2::new(b.x.max(p.x), b.y.max(p.y)),
            ])
        });
        let [a, b] = corners.unwrap_or([Point2::new(0.0, 0.0), Point2::new(10_000.0, 10_000.0)]);
        let room = 500.0;
        [
            Point2::new(a.x - room, a.y - room),
            Point2::new(b.x + room, b.y + room),
        ]
    }

    fn fitted(&self, size: Size) -> Transform {
        if let Some(crop) = self.crop {
            return Transform::fit(&crop, size);
        }
        let walls = self.walls.iter().flat_map(|w| w.faces);
        let walls = walls.flat_map(|f| f.points());
        let slabs = self.slabs.iter().flat_map(|s| &s.loops).flatten().copied();
        let lines = self
            .lines
            .iter()
            .flat_map(|l| [l.line].into_iter().chain(l.more.iter().copied()));
        let lines = lines.flat_map(|l| [l.start, l.end]);
        let drawings = self.drawings.iter().flat_map(PlacedDrawing::extent);
        let clouds = self.clouds.iter().flat_map(|(_, c)| c).copied();
        let built = walls
            .chain(slabs)
            .chain(lines)
            .chain(drawings)
            .chain(clouds);
        // With room round what is written for the writing itself.
        let margin = PAPER_TEXT * 2.0 * f64::from(self.scale);
        let marks = self.marks.iter().flat_map(|(_, mark)| match mark {
            Mark::Dimension(d) => d.points.clone(),
            Mark::Tag { at, .. } => vec![*at],
            Mark::Note(note) => {
                let written = notes::extent(note, f64::from(self.scale));
                written
                    .into_iter()
                    .chain(note.note.leaders().flatten().copied())
                    .collect()
            }
            Mark::Drawn(_, d) => {
                let fills = d.fills.iter().flat_map(|(points, _)| points.clone());
                let region = d.region.iter().flat_map(|r| r.loops.concat());
                let lines = d.lines.iter().flat_map(|(points, _)| points.clone());
                let lines = lines.chain(fills).chain(region);
                let words = d.label.iter().chain(&d.numbers).map(|(at, _)| *at);
                let words = words.chain(d.words.iter().map(|w| w.at));
                lines.chain(words).collect()
            }
        });
        let marks = marks.flat_map(|p| {
            let around = [(-margin, -margin), (margin, margin)];
            around.map(|(x, y)| Point2::new(p.x + x, p.y + y))
        });
        Transform::fit(&built.chain(marks).collect::<Vec<_>>(), size)
    }

    /// The plan on paper, at its own scale.
    pub fn drawing(&self) -> Drawing {
        let scale = f64::from(self.scale);
        let paper = |q: Point2| p(q.x / scale, q.y / scale);
        let path = |points: &[Point2]| points.iter().map(|q| paper(*q)).collect::<Vec<_>>();
        let line = |l: Line2| on_paper(l, scale);
        let mut d = Drawing::on(Category::Rooms.name());
        for room in &self.rooms {
            if let Some((space, fill)) = self.fill_in(room) {
                let loops = std::iter::once(&space.outline).chain(&space.islands);
                let loops: Vec<_> = loops.map(|l| path(l)).collect();
                d.fill(loops.clone(), rgb(fill.color));
                d.hatch(&loops, fill.hatch, &self.patterns, scale);
            }
        }
        d.layer = Category::ImportedDrawings.name();
        for placed in &self.drawings {
            let own = self.looks.get(&placed.id).and_then(|l| l.color);
            self.take_pen(&mut d, placed.id, false);
            for fill in placed.fills() {
                let loops = fill.loops.iter();
                let loops = loops.map(|l| l.iter().map(|q| paper(placed.place(*q))).collect());
                d.fill(loops.collect(), own.unwrap_or(rgb(fill.color)));
            }
            for shape in placed.paths() {
                let points = placed_points(placed, shape);
                d.line(
                    path(&points),
                    shape.width.unwrap_or(THIN),
                    own.unwrap_or(rgb(shape.color)),
                );
            }
            for text in placed.texts() {
                let color = own.unwrap_or(rgb(text.color));
                let (at, angle) = written(placed, text);
                d.push(Item::Text {
                    at: paper(at),
                    angle,
                    height: text.height / scale,
                    text: text.text.clone(),
                    color,
                    align: Align::Left,
                    look: Lettering::default(),
                });
            }
        }
        // Floors with a colour go under it, and otherwise all that is here is over it.
        if let Some(under) = &self.under {
            for slab in self.slabs.iter().filter(|s| s.category.is_slab()) {
                if let Some(fill) = self.fill_of(slab) {
                    d.fill(slab.loops.iter().map(|l| path(l)).collect(), fill);
                }
            }
            under.draw_on_paper(&mut d, scale, THIN);
        }
        for slab in &self.slabs {
            d.layer = slab.category.name();
            let ink = self.take_pen(&mut d, slab.id, false);
            if let Some(middle) = self.thin.get(&slab.id) {
                d.line(line(*middle), MEDIUM, ink);
                continue;
            }
            let fill = self.fill_of(slab);
            if slab.category.is_slab()
                && self.under.is_none()
                && let Some(fill) = fill
            {
                d.fill(slab.loops.iter().map(|l| path(l)).collect(), fill);
            }
            let pen = d.pen;
            for (i, outline) in slab.loops.iter().enumerate() {
                if let Some(fill) = fill.filter(|_| !slab.category.is_slab()) {
                    d.fill(vec![path(outline)], fill);
                }
                if self.linework.is_on(slab.id) {
                    self.relined(&mut d, slab.id, &closed(outline), THIN);
                } else if let (own, true) =
                    self.part_ink(slab.id, OpeningPart::Own(slab.part(i)), INK)
                {
                    d.pen = own.pen;
                    d.outline(path(outline), THIN, own.color());
                    d.pen = pen;
                } else {
                    d.outline(path(outline), THIN, ink);
                }
            }
            for (i, ridge) in slab.ridges.iter().enumerate() {
                match self.part_ink(slab.id, OpeningPart::Own(slab.ridge_part(i)), INK) {
                    (own, true) if !self.linework.is_on(slab.id) => {
                        d.pen = own.pen;
                        d.line(path(&ridge.points()), THIN, own.color());
                        d.pen = pen;
                    }
                    _ => self.relined(&mut d, slab.id, &ridge.points(), THIN),
                }
            }
            if let Some(laid) = self.faces.get(&slab.id) {
                let loops: Vec<_> = slab.loops.iter().map(|l| &l[..]).collect();
                let spacing = self.patterns.closest(laid.hatch, Sizes::paper(scale));
                let lines = self.patterns.laid(laid, &loops, Sizes::model(scale));
                let lines = lines.into_iter().map(|[a, b]| {
                    let on_paper = path(&[a, b]);
                    [on_paper[0], on_paper[1]]
                });
                d.hatched(lines.collect(), spacing);
            }
        }
        d.layer = Category::Walls.name();
        for (cut, fill, width) in [(false, SHEET, MEDIUM), (true, CUT_FILL, THICK * 1.5)] {
            let solid = self.walls.iter().filter(|w| !w.is_curtain);
            let walls = || solid.clone().filter(move |w| w.is_cut == cut);
            // Outlines go under all the fills, so walls that meet read as one,
            // unless the plan shows where they meet.
            let outlines = |d: &mut Drawing| {
                for wall in walls() {
                    for outline in &wall.outlines {
                        let ink = self.take_pen(d, wall.id, cut);
                        if self.wall_fill(cut, fill).is_some() && !self.joins_shown {
                            d.pen = d.pen.covered();
                        }
                        if !self.linework.is_on(wall.id) {
                            d.outline(path(outline), width, ink);
                            continue;
                        }
                        for (own, run) in self.linework.runs(wall.id, &closed(outline)) {
                            if own.is_none() {
                                d.line(path(&run), width, ink);
                            }
                        }
                    }
                }
            };
            if !self.joins_shown {
                outlines(&mut d);
            }
            for wall in walls() {
                if let Some(fill) = self.wall_fill(cut, fill) {
                    d.fill(wall.outlines.iter().map(|o| path(o)).collect(), fill);
                }
            }
            if self.joins_shown {
                outlines(&mut d);
            }
            for wall in walls() {
                for (own, run) in self.own_edges(wall) {
                    d.pen = own.pen;
                    d.line(path(&run), THIN, own.color());
                }
            }
        }
        for layer in &self.layer_shapes {
            let outlines: Vec<_> = layer.outlines.iter().map(|o| path(o)).collect();
            if self.style.is_colored() {
                d.fill(outlines.clone(), cut_color(layer.coat, false));
            }
            d.hatch(&outlines, layer.coat.hatch, &self.patterns, scale);
        }
        for (id, layer) in &self.layers {
            self.relined(&mut d, *id, &layer.points(), THIN);
        }
        for opening in self.walls.iter().flat_map(|w| &w.openings) {
            if opening.is_cut {
                d.layer = opening.category.name();
                for (part, points) in opening.lines() {
                    match self.part_ink(opening.id, part, INK) {
                        (own, true) if !self.linework.is_on(opening.id) => {
                            let pen = std::mem::replace(&mut d.pen, own.pen);
                            d.line(path(&points), THIN, own.color());
                            d.pen = pen;
                        }
                        _ => self.relined(&mut d, opening.id, &points, THIN),
                    }
                }
            }
        }
        d.layer = Category::Wires.name();
        d.pen = Pen::default();
        for wire in &self.wires {
            d.dashed(path(wire), THIN, INK);
        }
        for mark in &self.lines {
            d.layer = mark.category.name();
            let ink = self.take_pen(&mut d, mark.id, false);
            let mut points = line(mark.line);
            for part in &mark.more {
                points.extend(line(*part).into_iter().skip(1));
            }
            let (start, end) = (points[0], points[points.len() - 1]);
            let (x, y) = mark.line.direction_at(0.0);
            let last = mark.more.last().unwrap_or(&mark.line);
            let last = last.direction_at(last.length());
            match mark.category {
                Category::AreaBoundaries => d.line(points, MEDIUM, ink),
                Category::PropertyLines => d.dashed(points, THICK, ink),
                Category::PathsOfTravel => d.dashed(points, MEDIUM, ink),
                Category::GroundAreas => d.line(points, THIN, ink),
                Category::Lines if mark.dashed => d.dashed(points, THIN, ink),
                Category::Lines | Category::ModelText => d.line(points, THIN, ink),
                Category::Grids => {
                    d.dashed(points, THIN, ink);
                    let ends = [(start, -1.0, (x, y)), (end, 1.0, last)];
                    for (i, (at, way, (x, y))) in ends.into_iter().enumerate() {
                        if !mark.bubbles[i] {
                            continue;
                        }
                        let place = |[out, left]: [f64; 2]| {
                            let out = out * way;
                            p(at.x + x * out - y * left, at.y + y * out + x * left)
                        };
                        let name = GridName::new(mark.elbows[i]);
                        if let Some(elbow) = name.elbow {
                            d.line(elbow.map(place).to_vec(), THIN, ink);
                        }
                        let bubble = place(name.centre);
                        d.circle(bubble, GridName::RADIUS, MEDIUM, ink);
                        d.text(bubble, TEXT, &mark.name, ink, Align::Centre);
                    }
                }
                Category::Sections if mark.is_mark => {
                    d.circle(start, ELEVATION_MARK / 2.0, MEDIUM, ink);
                    let shape = elevation_arrow().map(|[ahead, left]| {
                        p(
                            start.x + x * ahead - y * left,
                            start.y + y * ahead + x * left,
                        )
                    });
                    d.fill(vec![shape.to_vec()], ink);
                    let name = p(
                        start.x + x * (ELEVATION_MARK + 1.5),
                        start.y + y * (ELEVATION_MARK + 1.5 + TEXT / 2.0),
                    );
                    let align = match x {
                        x if x > 0.5 => Align::Left,
                        x if x < -0.5 => Align::Right,
                        _ => Align::Centre,
                    };
                    d.text(name, TEXT, &mark.name, ink, align);
                }
                Category::Sections => {
                    let path: Vec<_> = mark.path.iter().map(|q| paper(*q)).collect();
                    let (start, end) = match path[..] {
                        [first, .., last] => (first, last),
                        _ => (start, end),
                    };
                    d.dashed(if path.is_empty() { points } else { path }, MEDIUM, ink);
                    for at in [start, end] {
                        let arrow = [
                            p(at.x + x * 2.5, at.y + y * 2.5),
                            p(at.x - y * 4.0, at.y + x * 4.0),
                            p(at.x - x * 2.5, at.y - y * 2.5),
                        ];
                        d.fill(vec![arrow.to_vec()], ink);
                    }
                    let name = p(start.x - x * 4.0, start.y - y * 4.0);
                    let align = if x >= 0.0 { Align::Right } else { Align::Left };
                    d.text(name, TEXT, &mark.name, ink, align);
                }
                // Room lines are for working with, not for showing.
                _ => {}
            }
        }
        d.layer = Category::Rooms.name();
        for room in &self.rooms {
            let at = paper(room.position);
            let ink = self.ink(room.id, INK).color();
            for (i, shown) in room.says().iter().enumerate() {
                let at = p(at.x, at.y + (1.0 - i as f64) * TEXT * 1.6);
                d.text(at, TEXT, shown, ink, Align::Centre);
            }
        }
        // Notes and tags that start inside a crop are kept whole, leaders and all.
        let is_cropped = self.crop.is_some() || self.shape.is_some();
        let starts_inside = |mark: &Mark| {
            let at = match mark {
                Mark::Note(n) => n.note.at,
                Mark::Tag { at, .. } => *at,
                _ => return false,
            };
            is_cropped && self.is_shown(at)
        };
        let mut whole = Drawing::on(Category::Tags.name());
        for (id, mark) in &self.marks {
            let d = if starts_inside(mark) {
                &mut whole
            } else {
                &mut d
            };
            d.layer = mark.layer();
            let ink = self.take_pen(d, *id, false);
            mark.add_to(d, scale, ink);
        }
        d.pen = Pen::default();
        d.layer = "Callouts";
        for callout in &self.callouts {
            callout.add_to(&mut d, paper);
        }
        if let Some(at) = self.survey {
            d.layer = "Survey Point";
            survey_mark(at, scale).add_to(&mut d, scale, INK);
        }
        if let Some(crop) = self.crop {
            d = d.cropped(crop.map(paper));
        }
        if let Some(shape) = &self.shape {
            d = d.within(&path(shape));
        }
        d.append(whole);
        d.layer = "Legend";
        if let Some((low, high)) = d.bounds().filter(|_| !self.key.fills.is_empty()) {
            let key = &self.key;
            let titled = !key.title.is_empty();
            // How wide and tall it is, on paper.
            let says = key
                .fills
                .iter()
                .map(|f| crate::drawing::width_of(&f.says, TEXT) + 8.0);
            let title = titled.then(|| crate::drawing::width_of(&key.title, TEXT * 1.2));
            let wide = says.chain(title).fold(0.0, f64::max);
            let tall = (key.fills.len() as f64 - 1.0) * 5.0 + if titled { 6.0 } else { 0.0 };
            let x = if key.corner.is_right() {
                high.x - wide
            } else {
                low.x
            };
            // Beyond the drawing, so as not to cover it.
            let mut top = match key.corner.is_upper() {
                true => high.y + 8.0 + tall,
                false => low.y - 8.0,
            };
            let low = p(x, low.y);
            if titled {
                d.text(p(low.x, top), TEXT * 1.2, &key.title, INK, Align::Left);
                top -= 6.0;
            }
            for (i, fill) in self.key.fills.iter().enumerate() {
                let y = top - i as f64 * 5.0;
                let swatch = [(0.0, -1.7), (6.0, -1.7), (6.0, 1.7), (0.0, 1.7)];
                let swatch = swatch.map(|(dx, dy)| p(low.x + dx, y + dy)).to_vec();
                d.fill(vec![swatch.clone()], rgb(fill.color));
                d.hatch(
                    std::slice::from_ref(&swatch),
                    fill.hatch,
                    &self.patterns,
                    scale,
                );
                d.outline(swatch, THIN, INK);
                d.text(p(low.x + 8.0, y), TEXT, &fill.says, INK, Align::Left);
            }
        }
        d
    }

    /// Where a room is and how it is filled, if it is.
    fn fill_in<'a>(&'a self, room: &'a RoomShape) -> Option<(&'a Enclosure, &'a ColorFill)> {
        let fill = self.key.fills.get(*self.colors.get(&room.id)?)?;
        Some((room.enclosure()?, fill))
    }

    /// Forgets how it was drawn, as when its colours change.
    pub fn redraw(&self) {
        self.drawing.clear();
    }

    /// How it is looked at, unless it shows everything by itself.
    pub fn looked_at(&self) -> Option<Transform> {
        self.view
    }

    pub fn set_view(&mut self, view: Option<Transform>) {
        self.view = view;
        self.drawing.clear();
    }

    /// Pans by a number of pixels, for benchmarking.
    pub fn pan(&mut self, dx: f64, size: Size) {
        let fit = || self.fitted(size);
        let mut view = self.view.unwrap_or_else(fit);
        view.centre.x += dx * view.scale;
        self.set_view(Some(view));
    }

    pub fn view<'a>(
        &'a self,
        doc: &'a Document,
        selected: &'a BTreeSet<ElementId>,
        tool: Option<&'a Tool>,
        trail: Option<Trail>,
        retype: Option<&'a Retype>,
    ) -> Element<'a, Message> {
        let plan = iced::widget::canvas(Canvas {
            plan: self,
            doc,
            selected,
            tool,
            trail,
        })
        .width(Fill)
        .height(Fill);
        if let Some(retype) = retype {
            let typed = iced::widget::text_input("", &retype.typed)
                .id("distance")
                .on_input(Message::Retyped)
                .on_submit(Message::RetypeDone)
                .size(12)
                .padding([2, 4])
                .width(72);
            let place = iced::Padding {
                left: (retype.at.x - 36.0).max(0.0),
                top: (retype.at.y - 11.0).max(0.0),
                ..iced::Padding::ZERO
            };
            return stack![plan, iced::widget::container(typed).padding(place)].into();
        }
        match &self.cast {
            None => plan.into(),
            Some(cast) => {
                let over = shader(Over { plan: self, cast });
                stack![plan, over.width(Fill).height(Fill)].into()
            }
        }
    }
}

fn is_in(at: Point2, [low, high]: [Point2; 2]) -> bool {
    at.x >= low.x && at.x <= high.x && at.y >= low.y && at.y <= high.y
}

/// All four corners of a box, anticlockwise from the lowest on the left.
pub fn corners([a, b]: [Point2; 2]) -> [Point2; 4] {
    [a, p(b.x, a.y), b, p(a.x, b.y)]
}

/// Height of writing on paper.
pub const PAPER_TEXT: f64 = 2.5;
/// How large numbers of steps are beside other writing, as they have to fit.
const SMALL: f64 = 0.7;

/// Something written on a plan.
#[derive(Debug, Clone)]
pub enum Mark {
    Dimension(DimensionShape),
    Tag {
        at: Point2,
        text: String,
        category: Category,
        /// What it points at, if it has lines to that.
        leaders: Vec<TagEnd>,
        angle: f64,
        /// Whether those end in arrowheads.
        arrow: bool,
    },
    Note(NoteShape),
    Drawn(Category, Drawn),
}

/// How large the mark of the survey point is across, in millimetres on paper.
const SURVEY_MARK: f64 = 6.0;

/// A triangle with a cross through it, where the survey point is.
pub fn survey_mark(at: Point2, scale: f64) -> Mark {
    let r = SURVEY_MARK / 2.0 * scale;
    let corner = |turn: f64| {
        let a = std::f64::consts::FRAC_PI_2 + turn * std::f64::consts::TAU / 3.0;
        Point2::new(at.x + r * a.cos(), at.y + r * a.sin())
    };
    let triangle = vec![corner(0.0), corner(1.0), corner(2.0), corner(0.0)];
    let across = vec![Point2::new(at.x - r, at.y), Point2::new(at.x + r, at.y)];
    let up = vec![Point2::new(at.x, at.y - r), Point2::new(at.x, at.y + r)];
    let drawn = Drawn {
        lines: vec![(triangle, false), (across, false), (up, false)],
        ..Drawn::default()
    };
    Mark::Drawn(Category::DetailLines, drawn)
}

/// Whether part of a detail item is there to hide what is under it, as white
/// paper would, rather than to be seen.
fn is_cover(fill: paramaxis_core::Color) -> bool {
    [fill.r, fill.g, fill.b] == [255; 3]
}

/// The lines that show an opening: its edges, and what is in it.
pub fn opening_lines(opening: &PlanOpening) -> Vec<Vec<Point2>> {
    opening.lines().into_iter().map(|(_, l)| l).collect()
}

/// Half of how wide and how tall the writing of a tag is, in the units of its
/// widest line and of its letters.
fn extent(text: &str, height: f64, width: impl Fn(&str) -> f64) -> [f64; 2] {
    let widest = text.lines().map(width).fold(0.0, f64::max);
    let lines = text.lines().count().max(1) as f64;
    [widest / 2.0, height * (0.8 * (lines - 1.0) + 1.0)]
}

/// How big a circle goes round that. Corners of several lines stay inside.
fn around([half, tall]: [f64; 2], height: f64) -> f64 {
    match tall > height {
        true => half.hypot(tall - height * 0.4),
        false => half.max(height),
    }
}

/// The lines of a tag, and how far above its middle each is in heights of its
/// letters.
fn stacked(text: &str) -> impl Iterator<Item = (&str, f64)> {
    let middle = text.lines().count().saturating_sub(1) as f64 / 2.0;
    let lines = text.lines().enumerate();
    lines.map(move |(i, line)| (line, (middle - i as f64) * 1.6))
}

impl Mark {
    pub fn layer(&self) -> &'static str {
        self.category().name()
    }

    pub fn category(&self) -> Category {
        match self {
            Self::Dimension(_) => Category::Dimensions,
            Self::Tag { .. } => Category::Tags,
            Self::Note(_) => Category::TextNotes,
            Self::Drawn(category, _) => *category,
        }
    }

    /// Puts it on paper, at a scale.
    pub fn add_to(&self, d: &mut Drawing, scale: f64, color: Color) {
        let paper = |q: &Point2| p(q.x / scale, q.y / scale);
        match self {
            Self::Dimension(shape) => {
                let points: Vec<_> = shape.points.iter().map(paper).collect();
                let (first, last) = (points[0], points[points.len() - 1]);
                let (x, y) = Line2::new(first, last).direction_at(0.0);
                let beyond = |q: Point2, by: f64| p(q.x + x * by, q.y + y * by);
                let style = &shape.style;
                // Each length is a dimension of its own in CAD files, with
                // what is drawn for it.
                let was = d.part;
                let first_part = d.dimensions.len();
                let count = shape.lengths.len().min(points.len().saturating_sub(1));
                let feet: Vec<_> = shape.witnesses.iter().map(|w| paper(&w.start)).collect();
                for k in 0..count {
                    let foot = |i: usize| feet.get(i).copied().unwrap_or(points[i]);
                    d.start_dimension(crate::drawing::PaperDimension {
                        ends: [foot(k), foot(k + 1)],
                        line: [points[k], points[k + 1]],
                        text: shape.text(shape.lengths[k]),
                        length: shape.lengths[k],
                    });
                }
                let part = |i: usize| (count > 0).then(|| first_part + i.min(count - 1));
                if count == 0 {
                    let ends = [beyond(first, -style.beyond), beyond(last, style.beyond)];
                    d.part = None;
                    d.line(ends.to_vec(), THIN, color);
                }
                for k in 0..count {
                    let from = match k {
                        0 => beyond(first, -style.beyond),
                        _ => points[k],
                    };
                    let to = match k + 1 == count {
                        true => beyond(last, style.beyond),
                        false => points[k + 1],
                    };
                    d.part = part(k);
                    d.line(vec![from, to], THIN, color);
                }
                for (i, (at, foot)) in points.iter().zip(&feet).enumerate() {
                    let gap = (at.x - foot.x).hypot(at.y - foot.y);
                    if gap > style.gap + 0.5 {
                        let (wx, wy) = ((at.x - foot.x) / gap, (at.y - foot.y) / gap);
                        let from = p(foot.x + wx * style.gap, foot.y + wy * style.gap);
                        let to = p(at.x + wx * style.past, at.y + wy * style.past);
                        d.part = part(i);
                        d.line(vec![from, to], THIN, color);
                    }
                }
                for (mark, filled) in shape.marks(scale) {
                    let mark: Vec<_> = mark.iter().map(paper).collect();
                    // It belongs to the point it is nearest.
                    let (sx, sy) = mark.iter().fold((0.0, 0.0), |(x, y), q| (x + q.x, y + q.y));
                    let n = mark.len().max(1) as f64;
                    let away = |q: &Point2| (q.x - sx / n).hypot(q.y - sy / n);
                    let nearest = points
                        .iter()
                        .enumerate()
                        .min_by(|a, b| away(a.1).total_cmp(&away(b.1)));
                    d.part = nearest.and_then(|(i, _)| part(i));
                    match filled {
                        true => d.fill(vec![mark], color),
                        false => d.line(mark, THICK, color),
                    }
                }
                for (k, (pair, length)) in points.windows(2).zip(&shape.lengths).enumerate() {
                    d.part = part(k);
                    let above = style.height * 1.1;
                    let middle = p(
                        (pair[0].x + pair[1].x) / 2.0 - y * above,
                        (pair[0].y + pair[1].y) / 2.0 + x * above,
                    );
                    let (over, under) = shape.text_apart(*length);
                    let below = p(
                        (pair[0].x + pair[1].x) / 2.0 + y * above,
                        (pair[0].y + pair[1].y) / 2.0 - x * above,
                    );
                    let written = std::iter::once((middle, over)).chain(under.map(|u| (below, u)));
                    for (at, text) in written {
                        d.push(Item::Text {
                            at,
                            angle: y.atan2(x),
                            height: style.height,
                            text,
                            color,
                            align: Align::Centre,
                            look: Lettering::default(),
                        });
                    }
                }
                d.part = was;
            }
            Self::Tag {
                at,
                text,
                category,
                leaders,
                angle,
                arrow,
            } => {
                let paths: Vec<_> = leaders.iter().map(|l| l.line.path(*at, l.anchor)).collect();
                for path in paths.iter().filter(|_| *arrow) {
                    let head = tag_head(path, scale);
                    d.fill(vec![head.iter().map(paper).collect()], color);
                }
                let at = paper(at);
                let place = |x: f64, y: f64| {
                    let (sin, cos) = angle.sin_cos();
                    p(at.x + x * cos - y * sin, at.y + x * sin + y * cos)
                };
                let write = |d: &mut Drawing, text: &str, up: f64| {
                    d.push(Item::Text {
                        at: place(0.0, up * TEXT),
                        angle: *angle,
                        height: TEXT,
                        text: text.into(),
                        color,
                        align: Align::Centre,
                        look: Lettering::default(),
                    });
                };
                for path in paths {
                    d.line(path.iter().map(paper).collect(), THIN, color);
                }
                if *category == Category::Rooms {
                    for (text, up) in stacked(text) {
                        write(d, text, up);
                    }
                    return;
                }
                let [half, h] = extent(text, TEXT, |l| crate::drawing::width_of(l, TEXT));
                let half = half.max(TEXT / 2.0) + 1.2;
                let shape = if is_round(*category) {
                    circle(at, around([half, h], TEXT))
                } else {
                    let corners = [(-half, -h), (half, -h), (half, h), (-half, h)];
                    corners.map(|(x, y)| place(x, y)).to_vec()
                };
                d.fill(vec![shape.clone()], SHEET);
                d.outline(shape, THIN, color);
                for (text, up) in stacked(text) {
                    write(d, text, up);
                }
            }
            Self::Note(note) => write_note(d, note, scale, color),
            Self::Drawn(_, drawn) => {
                for region in &drawn.region {
                    if let Some(fill) = region.color {
                        let loops = region.loops.iter();
                        let loops = loops.map(|l| l.iter().map(paper).collect()).collect();
                        d.fill(loops, rgb(fill));
                    }
                    let lines = region.lines.iter();
                    let lines = lines.map(|l| [paper(&l[0]), paper(&l[1])]).collect();
                    d.hatched(lines, region.spacing);
                }
                for (outline, fill) in &drawn.fills {
                    let outline: Vec<_> = outline.iter().map(paper).collect();
                    d.fill(vec![outline.clone()], rgb(*fill));
                    if !is_cover(*fill) {
                        d.outline(outline, THIN, color);
                    }
                }
                for (points, dashed) in &drawn.lines {
                    let points: Vec<_> = points.iter().map(paper).collect();
                    match dashed {
                        true => d.dashed(points, THIN, color),
                        false => d.line(points, THIN, color),
                    }
                }
                let usual = d.pen;
                for edge in &drawn.edges {
                    d.pen = usual.with(edge);
                    let points = edge.points.iter().map(paper).collect();
                    d.line(points, THIN, ink_of(edge.graphics).unwrap_or(color));
                }
                d.pen = usual;
                for (at, text) in &drawn.numbers {
                    d.text(paper(at), TEXT * SMALL, text, color, Align::Centre);
                }
                for words in &drawn.words {
                    d.push(Item::Text {
                        at: paper(&words.at),
                        angle: words.angle,
                        height: words.height,
                        text: words.says.clone(),
                        color,
                        align: Align::Centre,
                        look: Lettering::default(),
                    });
                }
                if let Some((at, text)) = &drawn.label {
                    let height = drawn.height.unwrap_or(TEXT);
                    d.text(paper(at), height, text, color, Align::Centre);
                }
                if let Some(note) = &drawn.note {
                    write_note(d, note, scale, color);
                }
            }
        }
    }

    pub fn new(doc: &Document, annotation: Annotation) -> Self {
        match annotation {
            Annotation::Dimension(shape) => Self::Dimension(shape),
            Annotation::Tag {
                at,
                value,
                category,
                ends,
                leader,
                angle,
                arrow,
                ..
            } => {
                let text = crate::properties::shown(doc, value.as_ref());
                Self::Tag {
                    at,
                    text: if text.is_empty() { "?".into() } else { text },
                    category,
                    leaders: if leader { ends } else { vec![] },
                    angle,
                    arrow,
                }
            }
            Annotation::Note(note) => Self::Note(note),
            Annotation::Drawn(category, drawn) => Self::Drawn(category, drawn),
        }
    }

    /// The writing that it is, if it is only that.
    pub fn note(&self) -> Option<&NoteShape> {
        match self {
            Self::Note(note) => Some(note),
            Self::Drawn(_, drawn) => drawn.note.as_deref(),
            _ => None,
        }
    }

    /// Whether a point is on it, for writing of some height.
    pub fn is_at(&self, p: Point2, text_height: f64, reach: f64) -> bool {
        let within = |at: Point2, left: f64, right: f64| {
            let (x, y) = (p.x - at.x, p.y - at.y);
            x >= left - reach && x <= right + reach && y.abs() <= text_height + reach
        };
        let width = |text: &str| text.chars().count() as f64 * text_height * 0.8;
        match self {
            Self::Dimension(d) => d.points.windows(2).any(|w| {
                let near = Line2::new(w[0], w[1]).nearest(p);
                Line2::new(near, p).length() <= reach
            }),
            Self::Tag {
                at,
                text,
                angle,
                leaders,
                ..
            } => {
                let paths = leaders.iter().map(|l| l.line.path(*at, l.anchor));
                let paths: Vec<_> = paths.collect();
                let mut parts = paths.iter().flat_map(|path| path.windows(2));
                if parts.any(|w| Line2::new(Line2::new(w[0], w[1]).nearest(p), p).length() <= reach)
                {
                    return true;
                }
                // As if it were level.
                let (sin, cos) = angle.sin_cos();
                let (x, y) = (p.x - at.x, p.y - at.y);
                let p = Point2::new(at.x + x * cos + y * sin, at.y - x * sin + y * cos);
                let within = |at: Point2, left: f64, right: f64| {
                    let (x, y) = (p.x - at.x, p.y - at.y);
                    x >= left - reach && x <= right + reach && y.abs() <= text_height + reach
                };
                let mut lines = stacked(text);
                lines.any(|(text, up)| {
                    let half = (width(text) / 2.0).max(text_height);
                    within(Point2::new(at.x, at.y + up * text_height), -half, half)
                })
            }
            Self::Note(note) => notes::is_at(note, text_height / PAPER_TEXT, p, reach),
            Self::Drawn(_, d) => {
                let edges = d.edges.iter().flat_map(|e| e.points.windows(2));
                let lines = d.lines.iter().flat_map(|(points, _)| points.windows(2));
                let mut lines = lines.chain(edges).map(|w| Line2::new(w[0], w[1]));
                let mut fills = d.fills.iter();
                let on_region = d.region.iter().any(|r| {
                    let mut lines = r.lines.iter().map(|[a, b]| Line2::new(*a, *b));
                    (r.color.is_some() && r.contains(p))
                        || lines.any(|l| Line2::new(l.nearest(p), p).length() <= reach)
                });
                let note = d.note.as_ref();
                on_region
                    || note.is_some_and(|n| notes::is_at(n, text_height / PAPER_TEXT, p, reach))
                    || fills.any(|(outline, _)| paramaxis_core::is_inside(outline, p))
                    || lines.any(|l| Line2::new(l.nearest(p), p).length() <= reach)
                    || d.label
                        .iter()
                        .chain(&d.numbers)
                        .any(|(at, text)| within(*at, -width(text) / 2.0, width(text) / 2.0))
                    || d.words.iter().any(|w| {
                        let tall = text_height * w.height / PAPER_TEXT;
                        let half = w.says.chars().count() as f64 * tall * 0.4;
                        // Along the writing, and up it.
                        let (sin, cos) = w.angle.sin_cos();
                        let (x, y) = (p.x - w.at.x, p.y - w.at.y);
                        (x * cos + y * sin).abs() <= half + reach
                            && (y * cos - x * sin).abs() <= tall / 2.0 + reach
                    })
            }
        }
    }

    pub fn draw(&self, frame: &mut Frame, view: Transform, scale: u32, ink: impl Into<Ink>) {
        let own: Ink = ink.into();
        let color = own.color();
        let size = frame.size();
        let height = (PAPER_TEXT * f64::from(scale) / view.scale) as f32;
        let screen = |p| view.to_screen(p, size);
        match self {
            Self::Dimension(d) => draw_dimensions(frame, d, view, scale, color),
            Self::Tag {
                at,
                text,
                category,
                leaders,
                angle,
                arrow,
            } => {
                let paths: Vec<_> = leaders.iter().map(|l| l.line.path(*at, l.anchor)).collect();
                for path in paths.iter().filter(|_| *arrow) {
                    let head = tag_head(path, f64::from(scale));
                    let head = Path::new(|p| {
                        p.move_to(screen(head[0]));
                        head[1..].iter().for_each(|q| p.line_to(screen(*q)));
                        p.close();
                    });
                    frame.fill(&head, tone(color));
                }
                let at = screen(*at);
                // Upwards is the other way on the screen.
                let turn = -*angle as f32;
                let place = |x: f32, y: f32| {
                    let (sin, cos) = turn.sin_cos();
                    Point::new(at.x + x * cos - y * sin, at.y + x * sin + y * cos)
                };
                for points in paths {
                    let path = Path::new(|path| add_line(path, &points, view, size));
                    frame.stroke(&path, own.stroke(0.8));
                }
                if *category == Category::Rooms {
                    for (text, up) in stacked(text) {
                        let at = place(0.0, -up as f32 * height);
                        write(frame, text, at, turn, height, color, true);
                    }
                    return;
                }
                let tall = f64::from(height);
                // As it is in print.
                let wide = |line: &str| crate::drawing::width_of(line, tall);
                let [half, h] = extent(text, tall, wide);
                let half = half.max(tall * 0.5) + tall * 1.2 / PAPER_TEXT;
                let round = around([half, h], tall) as f32;
                let (w, h) = (half as f32, h as f32);
                let shape = match category {
                    Category::Doors => Path::circle(at, round),
                    _ => {
                        let corners = [(-w, -h), (w, -h), (w, h), (-w, h)];
                        Path::new(|path| {
                            path.move_to(place(-w, -h));
                            corners[1..]
                                .iter()
                                .for_each(|(x, y)| path.line_to(place(*x, *y)));
                            path.close();
                        })
                    }
                };
                frame.fill(&shape, tone(SHEET));
                frame.stroke(&shape, own.stroke(1.0));
                for (text, up) in stacked(text) {
                    let at = place(0.0, -up as f32 * height);
                    write(frame, text, at, turn, height, color, true);
                }
            }
            Self::Note(note) => draw_note(frame, note, view, scale, own),
            Self::Drawn(_, d) => {
                for region in &d.region {
                    let edge = Path::new(|path| {
                        for points in &region.loops {
                            path.move_to(screen(points[0]));
                            points[1..].iter().for_each(|p| path.line_to(screen(*p)));
                            path.close();
                        }
                    });
                    if let Some(fill) = region.color {
                        let fill = canvas::Fill {
                            style: tone(rgb(fill)).into(),
                            rule: canvas::fill::Rule::EvenOdd,
                        };
                        frame.fill(&edge, fill);
                    }
                    if region.spacing * f64::from(scale) / view.scale >= 2.5 {
                        let lines = Path::new(|path| {
                            for [a, b] in &region.lines {
                                path.move_to(screen(*a));
                                path.line_to(screen(*b));
                            }
                        });
                        let ink = if color == INK { HATCH } else { color };
                        // What is under it may be as pale as the lines are in
                        // the dark.
                        if is_dark() && region.color.is_none() {
                            let round = Color::WHITE.scale_alpha(0.7);
                            frame.stroke(&lines, stroke(round, 2.5));
                        }
                        frame.stroke(&lines, stroke(ink, 0.5));
                    }
                    if region.is_open && color != INK {
                        frame.stroke(&edge, own.stroke(0.8));
                    }
                }
                for (outline, fill) in &d.fills {
                    let path = Path::new(|path| {
                        path.move_to(screen(outline[0]));
                        outline[1..].iter().for_each(|p| path.line_to(screen(*p)));
                        path.close();
                    });
                    frame.fill(&path, tone(rgb(*fill)));
                    // One that is picked has to show somehow.
                    if !is_cover(*fill) || color != INK {
                        frame.stroke(&path, own.stroke(0.8));
                    }
                }
                for (points, is_dashed) in &d.lines {
                    let path = Path::new(|path| {
                        path.move_to(screen(points[0]));
                        points[1..].iter().for_each(|p| path.line_to(screen(*p)));
                    });
                    let style = match is_dashed {
                        true => own.dashed(),
                        false => own.stroke(0.8),
                    };
                    frame.stroke(&path, style);
                }
                for edge in &d.edges {
                    let path = Path::new(|path| {
                        path.move_to(screen(edge.points[0]));
                        edge.points[1..]
                            .iter()
                            .for_each(|p| path.line_to(screen(*p)));
                    });
                    let ink = Ink {
                        // What is picked shows that first.
                        color: match color == ACCENT {
                            true => own.color,
                            false => ink_of(edge.graphics).or(own.color),
                        },
                        pen: own.pen.with(edge),
                        ..own
                    };
                    frame.stroke(&path, ink.stroke(0.8));
                }
                let small = height * SMALL as f32;
                for (at, text) in &d.numbers {
                    write(frame, text, screen(*at), 0.0, small, color, true);
                }
                for words in &d.words {
                    let own = height * (words.height / PAPER_TEXT) as f32;
                    let turn = -words.angle as f32;
                    write(frame, &words.says, screen(words.at), turn, own, color, true);
                }
                if let Some((at, text)) = &d.label {
                    let own = d.height.map(|h| h / PAPER_TEXT).unwrap_or(1.0) as f32;
                    write(frame, text, screen(*at), 0.0, height * own, color, true);
                }
                if let Some(note) = &d.note {
                    draw_note(frame, note, view, scale, own);
                }
            }
        }
    }
}

/// Puts a note on paper, at a scale.
fn write_note(d: &mut Drawing, note: &NoteShape, scale: f64, color: Color) {
    let paper = |q: &Point2| p(q.x / scale, q.y / scale);
    for run in notes::placed(note, scale) {
        d.push(Item::Text {
            at: paper(&run.at),
            angle: 0.0,
            height: run.height,
            text: run.text.clone(),
            color,
            align: run.align,
            look: run.look,
        });
        if let Some(under) = run.underline(note.height, scale) {
            let width = note.height * notes::UNDERLINE;
            d.line(under.iter().map(paper).collect(), width, color);
        }
    }
    for leader in notes::leaders(note, scale) {
        d.line(leader.points.iter().map(paper).collect(), THIN, color);
        d.fill(vec![leader.head.iter().map(paper).collect()], color);
    }
}

pub fn draw_note(frame: &mut Frame, note: &NoteShape, view: Transform, scale: u32, own: Ink) {
    let (size, color) = (frame.size(), own.color());
    let screen = |p| view.to_screen(p, size);
    let paper = f64::from(scale);
    let height = (note.height * paper / view.scale) as f32;
    for run in notes::placed(note, paper) {
        let at = screen(run.at);
        write_aligned(
            frame,
            &run.text,
            at,
            0.0,
            (run.height * paper / view.scale) as f32,
            color,
            (run.align, run.look),
        );
        if let Some([a, b]) = run.underline(note.height, paper).filter(|_| height >= 2.0) {
            let stroke = Stroke {
                width: (height * notes::UNDERLINE as f32).max(0.5),
                ..own.stroke(1.0)
            };
            frame.stroke(&Path::line(screen(a), screen(b)), stroke);
        }
    }
    for leader in notes::leaders(note, paper) {
        let line = Path::new(|path| {
            path.move_to(screen(leader.points[0]));
            leader.points[1..]
                .iter()
                .for_each(|p| path.line_to(screen(*p)));
        });
        frame.stroke(&line, own.stroke(0.8));
        let head = Path::new(|path| {
            path.move_to(screen(leader.head[0]));
            leader.head[1..]
                .iter()
                .for_each(|p| path.line_to(screen(*p)));
            path.close();
        });
        frame.fill(&head, tone(color));
    }
}

/// The arrowhead at the far end of the line of a tag, so many millimetres to
/// each on paper.
fn tag_head(path: &[Point2], paper: f64) -> [Point2; 3] {
    let back: Vec<_> = path.iter().rev().copied().collect();
    notes::pointing(back, paper).head
}

/// Writes text to scale, at an angle in radians. Too small to read, it is left out.
pub fn write(
    frame: &mut Frame,
    text: &str,
    at: Point,
    angle: f32,
    height: f32,
    color: Color,
    centred: bool,
) {
    let align = if centred { Align::Centre } else { Align::Left };
    write_aligned(
        frame,
        text,
        at,
        angle,
        height,
        color,
        (align, Lettering::default()),
    );
}

fn write_aligned(
    frame: &mut Frame,
    text: &str,
    at: Point,
    angle: f32,
    height: f32,
    color: Color,
    (align, look): (Align, Lettering),
) {
    if height < 2.0 {
        return;
    }
    frame.with_save(|frame| {
        frame.translate(at - Point::ORIGIN);
        if angle != 0.0 {
            frame.rotate(angle);
        }
        frame.fill_text(Text {
            content: text.into(),
            position: Point::ORIGIN,
            color: tone(color),
            // Capitals are about seven tenths as tall as the font's size.
            size: (height / crate::pdf::CAPITALS as f32).into(),
            align_x: match align {
                Align::Left => iced::widget::text::Alignment::Left,
                Align::Centre => iced::widget::text::Alignment::Center,
                Align::Right => iced::widget::text::Alignment::Right,
            },
            align_y: alignment::Vertical::Center,
            font: notes::font(look),
            ..Text::default()
        });
    });
}

fn draw_dimensions(
    frame: &mut Frame,
    d: &DimensionShape,
    view: Transform,
    scale: u32,
    color: Color,
) {
    let size = frame.size();
    let screen = |p| view.to_screen(p, size);
    // A millimetre on paper.
    let paper = (f64::from(scale) / view.scale) as f32;
    let points: Vec<_> = d.points.iter().map(|p| screen(*p)).collect();
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return;
    };
    let length = first.distance(*last).max(1e-3);
    let along = (*last - *first) * (1.0 / length);
    let style = &d.style;
    let [gap_to, past, beyond] = [style.gap, style.past, style.beyond].map(|v| v as f32 * paper);
    frame.stroke(
        &Path::line(*first - along * beyond, *last + along * beyond),
        stroke(color, 0.8),
    );
    for (point, witness) in points.iter().zip(&d.witnesses) {
        let foot = screen(witness.start);
        let gap = foot.distance(*point);
        if gap > gap_to + paper * 0.5 {
            let way = (*point - foot) * (1.0 / gap);
            let line = Path::line(foot + way * gap_to, *point + way * past);
            frame.stroke(&line, stroke(color, 0.6));
        }
    }
    for (mark, filled) in d.marks(f64::from(scale)) {
        let path = Path::new(|path| {
            path.move_to(screen(mark[0]));
            mark[1..].iter().for_each(|p| path.line_to(screen(*p)));
        });
        match filled {
            true => frame.fill(&path, tone(color)),
            false => frame.stroke(&path, stroke(color, 1.8)),
        }
    }
    let angle = along.y.atan2(along.x);
    let height = style.height as f32 * paper;
    for (pair, length) in points.windows(2).zip(&d.lengths) {
        let middle = mid(pair[0], pair[1]);
        let above = iced::Vector::new(along.y, -along.x) * (height * 1.1);
        let (over, under) = d.text_apart(*length);
        write(frame, &over, middle + above, angle, height, color, true);
        if let Some(under) = under {
            write(frame, &under, middle - above, angle, height, color, true);
        }
    }
}

/// Where the number of a distance is, on the screen. One in a dimension that
/// was there already is beside the line, as it is written.
fn gauge_place(gauge: &Gauge, view: Transform, size: Size, scale: u32) -> Point {
    let [a, b] = [0, 1].map(|i| view.to_screen(gauge.shape.points[i], size));
    let middle = mid(a, b);
    if gauge.dimension.is_none() {
        return middle;
    }
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let length = dx.hypot(dy).max(1e-3);
    // It reads from the left, or failing that upwards, and is above its line.
    let back = dx < -1e-3 || (dx.abs() <= 1e-3 && dy > 0.0);
    let turn = if back { -1.0 } else { 1.0 };
    let tall = gauge.shape.style.height;
    let height = (tall * f64::from(scale) / view.scale) as f32 * 1.1 * turn;
    Point::new(
        middle.x + dy / length * height,
        middle.y - dx / length * height,
    )
}

fn draw_gauge(frame: &mut Frame, gauge: &Gauge, view: Transform, scale: u32) {
    let size = frame.size();
    let place = gauge_place(gauge, view, size, scale);
    let shown = gauge.shape.text(gauge.length());
    let ends = [0, 1].map(|i| view.to_screen(gauge.shape.points[i], size));
    if gauge.dimension.is_some() {
        // Over the number that is there, and just like it but for its colour.
        let (dx, dy) = (ends[1].x - ends[0].x, ends[1].y - ends[0].y);
        let back = dx < -1e-3 || (dx.abs() <= 1e-3 && dy > 0.0);
        let angle = if back { (-dy).atan2(-dx) } else { dy.atan2(dx) };
        let tall = gauge.shape.style.height;
        let height = (tall * f64::from(scale) / view.scale) as f32;
        write(frame, &shown, place, angle, height, ACCENT, true);
        return;
    }
    frame.stroke(&Path::line(ends[0], ends[1]), stroke(ACCENT, 1.0));
    for (end, witness) in ends.into_iter().zip(&gauge.shape.witnesses) {
        let foot = view.to_screen(witness.start, size);
        frame.stroke(&Path::line(foot, end), stroke(ACCENT.scale_alpha(0.6), 1.0));
        frame.fill(&Path::circle(end, 2.5), tone(ACCENT));
    }
    label(frame, shown, place, ACCENT);
    if gauge.references.is_some() {
        // A small dimension, for keeping it as one.
        let at = |x: f32, y: f32| Point::new(place.x + x, place.y + KEEP + y);
        frame.fill_rectangle(
            at(-9.0, -7.0),
            Size::new(18.0, 14.0),
            tone(SHEET.scale_alpha(0.85)),
        );
        let mark = Path::new(|path| {
            for (a, b) in [
                (at(-6.0, 0.0), at(6.0, 0.0)),
                (at(-6.0, -4.0), at(-6.0, 4.0)),
                (at(6.0, -4.0), at(6.0, 4.0)),
            ] {
                path.move_to(a);
                path.line_to(b);
            }
        });
        frame.stroke(&mark, stroke(ACCENT, 1.2));
    }
}

/// A padlock, or the mark for equal spacing, as it is now.
pub fn draw_hold(frame: &mut Frame, hold: &Message, place: Point) {
    let at = |x: f32, y: f32| Point::new(place.x + x, place.y + y);
    let back = Path::circle(place, 10.0);
    frame.fill(&back, tone(SHEET.scale_alpha(0.85)));
    match hold {
        Message::Lock(_, _, on) => {
            let body = Path::rectangle(at(-5.0, -1.0), Size::new(10.0, 7.0));
            // Open, it has come out on one side.
            let foot = if *on { -1.0 } else { -4.0 };
            let bow = Path::new(|path| {
                path.move_to(at(-3.0, -1.0));
                path.line_to(at(-3.0, -4.0));
                path.bezier_curve_to(at(-3.0, -8.0), at(3.0, -8.0), at(3.0, -4.0));
                path.line_to(at(3.0, foot));
            });
            frame.stroke(&bow, stroke(ACCENT, 1.4));
            if *on {
                frame.fill(&body, tone(ACCENT));
            }
            frame.stroke(&body, stroke(ACCENT, 1.4));
        }
        Message::Unpin(_) => {
            let head = Path::new(|path| {
                for (i, p) in [
                    (-3.0, -7.0),
                    (3.0, -7.0),
                    (2.0, -2.0),
                    (5.0, 1.0),
                    (-5.0, 1.0),
                    (-2.0, -2.0),
                ]
                .into_iter()
                .enumerate()
                {
                    match i {
                        0 => path.move_to(at(p.0, p.1)),
                        _ => path.line_to(at(p.0, p.1)),
                    }
                }
                path.close();
            });
            frame.fill(&head, tone(ACCENT));
            frame.stroke(&Path::line(at(0.0, 1.0), at(0.0, 7.0)), stroke(ACCENT, 1.4));
        }
        Message::Count(count, _) => {
            bare_label(frame, count.to_string(), place, ACCENT);
        }
        Message::Equal(_, on) => {
            bare_label(frame, "EQ".into(), place, ACCENT);
            if !on {
                let line = Path::line(at(-9.0, 6.0), at(9.0, -6.0));
                frame.stroke(&line, stroke(ACCENT, 1.2));
            }
        }
        _ => {}
    }
}

/// From one place on the screen to another.
type FromTo = (Point, Point);

struct Canvas<'a> {
    plan: &'a Plan,
    doc: &'a Document,
    selected: &'a BTreeSet<ElementId>,
    tool: Option<&'a Tool>,
    /// Of the walkthrough that is open beside it.
    trail: Option<Trail>,
}

#[derive(Default)]
struct State {
    pan: Option<Drag>,
    /// Where the left button went down, when selecting.
    press: Option<Point>,
    /// Whether something is being dragged with it.
    dragging: bool,
    /// The edge of the crop that is held.
    edge: Option<usize>,
    /// The edge of a callout that is held, or all of it, and where it was
    /// taken to last.
    callout: Option<(usize, Point2)>,
    /// What is held of a walkthrough, where that was pressed, and where it has
    /// been taken to.
    walk: Option<(Hold, Point, Option<Point2>)>,
    /// The last click, as the next may make a double one.
    last: Option<(Instant, Point)>,
    modifiers: keyboard::Modifiers,
    /// The end of a grid that is held, and where that was.
    grip: Option<(ElementId, usize, Point)>,
    note: Option<notes::Held>,
}

impl Canvas<'_> {
    fn transform(&self, size: Size) -> Transform {
        self.plan.transform(size)
    }

    /// Distances from what is selected that can be typed anew, if it is one
    /// thing only.
    fn gauges(&self, size: Size) -> Vec<Gauge> {
        match self.selected.first() {
            Some(id) if self.selected.len() == 1 && self.tool.is_none() => {
                let clear = self.transform(size).scale * 26.0;
                self.plan.gauges(self.doc, *id, clear)
            }
            _ => vec![],
        }
    }

    /// The grid or reference plane that is selected, if nothing else is.
    fn upright(&self) -> Option<&PlanLine> {
        let id = match self.selected.first() {
            Some(id) if self.selected.len() == 1 && self.tool.is_none() => *id,
            _ => return None,
        };
        let is_one = |c| matches!(c, Category::Grids | Category::ReferencePlanes);
        let mut lines = self.plan.lines.iter();
        lines.find(|l| l.id == id && is_one(l.category))
    }

    /// The writing that is selected, if nothing else is.
    fn note(&self) -> Option<(ElementId, notes::Chosen<'_>)> {
        self.tool
            .is_none()
            .then(|| notes::chosen(&self.plan.marks, self.selected))?
    }

    /// Both ends of that on the screen.
    fn upright_ends(&self, size: Size) -> Option<(&PlanLine, Ends)> {
        let on = self.upright()?;
        let last = *on.more.last().unwrap_or(&on.line);
        Some((on, Ends::of(on.line, last, self.transform(size), size)))
    }

    /// The section that is selected, if nothing else is.
    fn section(&self) -> Option<ElementId> {
        let id = *self.selected.first()?;
        let is_alone = self.selected.len() == 1 && self.tool.is_none();
        let is_one = || self.doc.category(id) == Ok(Category::Sections);
        (is_alone && is_one()).then_some(id)
    }

    /// What distances are rounded to at this scale.
    fn step(&self, size: Size) -> f64 {
        paramaxis_tools::length_increment(f64::from(REACH) * self.transform(size).scale)
    }

    /// Where that can be taken hold of.
    fn section_grips(&self, size: Size) -> Vec<Point> {
        let view = self.transform(size);
        let grips = self.section().map(|id| self.doc.section_grips(id));
        let grips = grips.and_then(Result::ok).unwrap_or_default();
        grips.into_iter().map(|p| view.to_screen(p, size)).collect()
    }

    /// The end of it that is at a place.
    fn grip_at(&self, at: Point, size: Size) -> Option<(ElementId, usize)> {
        if let Some(id) = self.section() {
            let grips = self.section_grips(size);
            return Some((id, grips.iter().position(|p| p.distance(at) <= 7.0)?));
        }
        let (on, ends) = self.upright_ends(size)?;
        if let Some(end) = ends.at.iter().position(|p| p.distance(at) <= 7.0) {
            return Some((on.id, end));
        }
        let corners = self.corners(size);
        if let Some(corner) = corners.iter().position(|p| p.distance(at) <= 7.0) {
            return Some((on.id, CORNERS + corner));
        }
        // Its names come after its ends.
        let names = (on.category == Category::Grids).then(|| Names::of(on).centres(ends))?;
        let near = |end: &usize| on.bubbles[*end] && names[*end].distance(at) <= 12.0;
        Some((on.id, NAMES + (0..2).find(near)?))
    }

    /// Where the grid that is selected turns, on the screen.
    fn corners(&self, size: Size) -> Vec<Point> {
        let view = self.transform(size);
        let parts = self.upright().map(|on| on.more.iter());
        let parts = parts.into_iter().flatten();
        parts.map(|p| view.to_screen(p.start, size)).collect()
    }

    /// Where a corner that is held goes: level with or above those either side
    /// of it if it nearly is, or else to a round distance from the one before.
    fn cornered(&self, id: ElementId, corner: usize, at: Point, size: Size) -> Option<Point2> {
        let on = self.plan.lines.iter().find(|l| l.id == id)?;
        let before = match corner {
            0 => on.line,
            _ => *on.more.get(corner - 1)?,
        };
        let sides = [before.start, on.more.get(corner)?.end];
        let view = self.transform(size);
        let (at, step) = (view.to_model(at, size), self.step(size));
        let reach = f64::from(REACH) * view.scale;
        let settle = |want: f64, sides: [f64; 2]| {
            let near = sides.into_iter().filter(|s| (s - want).abs() <= reach);
            near.min_by(|a, b| (a - want).abs().total_cmp(&(b - want).abs()))
                .unwrap_or_else(|| sides[0] + ((want - sides[0]) / step).round() * step)
        };
        let x = settle(at.x, sides.map(|p| p.x));
        Some(Point2::new(x, settle(at.y, sides.map(|p| p.y))))
    }

    /// Where the tick for the name at each end of a grid is.
    fn ticks(&self, size: Size) -> Option<(&PlanLine, [Point; 2])> {
        let (on, ends) = self.upright_ends(size)?;
        (on.category == Category::Grids).then(|| {
            let [a, b] = Names::of(on).centres(ends);
            let [back, on_] = ends.along;
            (on, [a + back * -24.0, b + on_ * 24.0])
        })
    }

    /// How far to the left of its grid a name that is held goes, on paper:
    /// whole millimetres, and straight in front if it is nearly so.
    fn bent(&self, id: ElementId, end: usize, at: Point, size: Size) -> Option<f64> {
        let (on, ends) = self.upright_ends(size).filter(|(on, _)| on.id == id)?;
        let (a, along) = (*ends.at.get(end)?, *ends.along.get(end)?);
        debug_assert_eq!(on.category, Category::Grids);
        let left = (at.x - a.x) * along.y - (at.y - a.y) * along.x;
        let aside = f64::from(left / PER_PAPER).round().clamp(-200.0, 200.0);
        Some(if aside.abs() < 3.0 { 0.0 } else { aside })
    }

    fn bubble_at(&self, at: Point, size: Size) -> Option<Message> {
        let (on, ticks) = self.ticks(size)?;
        let end = ticks.iter().position(|p| p.distance(at) <= 9.0)?;
        Some(Message::Bubble(on.id, end, !on.bubbles[end]))
    }

    /// Where an end that is held goes: level with that of another of its kind,
    /// or else so that its length is round.
    fn gripped(&self, id: ElementId, end: usize, at: Point, size: Size) -> Option<Point2> {
        let on = self.plan.lines.iter().find(|l| l.id == id && end < NAMES)?;
        let view = self.transform(size);
        let own = match end {
            0 => on.line,
            _ => *on.more.last().unwrap_or(&on.line),
        };
        let (way, at) = (own.direction_at(0.0), view.to_model(at, size));
        if own.is_arc() {
            return Some(own.at(own.distance_along(at)));
        }
        let fixed = [own.end, own.start][end];
        let along = |p: Point2| (p.x - fixed.x) * way.0 + (p.y - fixed.y) * way.1;
        let (want, reach) = (along(at), f64::from(REACH) * view.scale);
        let others = self.plan.lines.iter();
        let others = others.filter(|l| l.id != id && l.category == on.category);
        let ends = others
            .filter(|l| !l.line.is_arc())
            .flat_map(|l| [l.line.start, l.line.end]);
        let near = ends.map(along).filter(|d| (d - want).abs() <= reach);
        let near = near.min_by(|a, b| (a - want).abs().total_cmp(&(b - want).abs()));
        let step = paramaxis_tools::length_increment(reach);
        let to = near.unwrap_or_else(|| (want / step).round() * step);
        Some(Point2::new(fixed.x + way.0 * to, fixed.y + way.1 * to))
    }

    fn draw_grips(&self, frame: &mut Frame, state: &State, cursor: Option<Point>) {
        let size = frame.size();
        let view = self.transform(size);
        if let Some(id) = self.section() {
            let draw = |frame: &mut Frame, corners: &[Point2], pen: canvas::Stroke<'static>| {
                for side in corners.windows(2) {
                    let [a, b] = [side[0], side[1]].map(|p| view.to_screen(p, size));
                    frame.stroke(&Path::line(a, b), pen);
                }
            };
            if let Some((_, grip, from)) = state.grip
                && let Some(at) = cursor.filter(|at| from.distance(*at) >= BOX_THRESHOLD)
            {
                let to = view.to_model(at, size);
                let dragged = self.doc.section_dragged(id, grip, to, self.step(size));
                if let Ok([path, reach]) = dragged {
                    draw(frame, &path, stroke(ACCENT, 1.5));
                    draw(frame, &reach, dashed(ACCENT));
                }
            } else if let Ok(reach) = self.doc.section_reach(id) {
                draw(frame, &reach, dashed(ACCENT));
            }
            for at in self.section_grips(size) {
                let grip = Path::circle(at, 4.5);
                frame.fill(&grip, tone(SHEET));
                frame.stroke(&grip, stroke(ACCENT, 1.5));
            }
            return;
        }
        if let Some((id, end, from)) = state.grip
            && end >= CORNERS
            && let Some(at) = cursor.filter(|at| from.distance(*at) >= BOX_THRESHOLD)
        {
            let to = self.cornered(id, end - CORNERS, at, size);
            let parts = to.and_then(|to| self.doc.cornered(id, end - CORNERS, to).ok());
            for part in parts.unwrap_or_default() {
                frame.stroke(&path_of(part, view, size), stroke(ACCENT, 1.2));
            }
        } else if let Some((id, end, from)) = state.grip
            && end >= NAMES
            && let Some(at) = cursor.filter(|at| from.distance(*at) >= BOX_THRESHOLD)
            && let Some(aside) = self.bent(id, end - NAMES, at, size)
            && let Some((on, ends)) = self.upright_ends(size)
        {
            let mut names = Names::of(on);
            names.aside[end - NAMES] = aside;
            let pen = stroke(ACCENT, 1.2);
            if let Some(elbow) = names.elbow(ends, end - NAMES) {
                frame.stroke(&elbow, pen);
            }
            let centre = names.centres(ends)[end - NAMES];
            frame.stroke(&Path::circle(centre, 12.0), pen);
        } else if let Some((id, end, from)) = state.grip
            && let Some(at) = cursor.filter(|at| from.distance(*at) >= BOX_THRESHOLD)
            && let Some(to) = self.gripped(id, end, at, size)
        {
            for (_, line) in self.doc.stretched(id, end, to).unwrap_or_default() {
                frame.stroke(&path_of(line, view, size), stroke(ACCENT, 1.2));
            }
        }
        let Some((_, ends)) = self.upright_ends(size) else {
            return;
        };
        for at in ends.at.into_iter().chain(self.corners(size)) {
            let grip = Path::circle(at, 4.5);
            frame.fill(&grip, tone(SHEET));
            frame.stroke(&grip, stroke(ACCENT, 1.5));
        }
        let Some((on, ticks)) = self.ticks(size) else {
            return;
        };
        for (at, is_on) in ticks.into_iter().zip(on.bubbles) {
            draw_tick(frame, at, is_on);
        }
    }

    /// What changes whether the dimension that is selected holds its lengths,
    /// with where each is on the screen.
    fn holds(&self, size: Size) -> Vec<(Message, Point)> {
        let mut holds = self.lengths_held(size);
        holds.extend(self.pins(size));
        let count = self.array(size);
        holds.extend(count.map(|(n, at, _)| (Message::Count(n, at), at)));
        holds
    }

    /// Those of what is selected that are held where they are.
    fn pins(&self, size: Size) -> Vec<(Message, Point)> {
        // More would hide what they are on.
        const MOST: usize = 50;
        if self.tool.is_some() {
            return vec![];
        }
        let view = self.transform(size);
        let pinned = self.selected.iter().filter(|id| self.doc.is_pinned(**id));
        let places = pinned.take(MOST).filter_map(|id| {
            let points = self.doc.plan_extent(*id);
            let count = points.len() as f64;
            let sum = |pick: fn(&Point2) -> f64| points.iter().map(pick).sum::<f64>() / count;
            let middle = Point2::new(sum(|p| p.x), sum(|p| p.y));
            (count > 0.0).then(|| (Message::Unpin(*id), view.to_screen(middle, size)))
        });
        places.collect()
    }

    /// The array that all of what is selected is in: how many
    /// there are, where that is written, and lines that show what it counts.
    fn array(&self, size: Size) -> Option<(usize, Point, [FromTo; 2])> {
        let first = self.selected.first().filter(|_| self.tool.is_none())?;
        let group = self.doc.group_of(*first)?;
        let step = self.doc.group(group).ok()?.array?.step;
        let all = self.doc.array_of(group);
        let is_in = |id: &ElementId| self.doc.group_of(*id).is_some_and(|g| all.contains(&g));
        if !self.selected.iter().all(is_in) {
            return None;
        }
        let view = self.transform(size);
        let at = |id: &ElementId| Some(self.doc.group(*id).ok()?.position);
        let (start, end) = (at(all.first()?)?, at(all.last()?)?);
        let ends = [start, end].map(|p| view.to_screen(p, size));
        Some(match step {
            paramaxis_core::ArrayStep::Ring(centre, _) => {
                let centre = view.to_screen(centre, size);
                (all.len(), centre, ends.map(|end| (centre, end)))
            }
            paramaxis_core::ArrayStep::Row(_) => {
                let along = ends[1] - ends[0];
                let length = along.x.hypot(along.y).max(1e-3);
                let aside = iced::Vector::new(-along.y / length, along.x / length);
                // Clear of everything in the first of them.
                let members = self.doc.group(all[0]).ok()?.members().iter();
                let points = members.flat_map(|id| self.doc.plan_extent(*id));
                let out = points.map(|p| {
                    let by = view.to_screen(p, size) - ends[0];
                    by.x * aside.x + by.y * aside.y
                });
                let by = aside * (out.fold(0.0, f32::max) + 24.0);
                let line = ends.map(|end| end + by);
                let middle = mid(line[0], line[1]);
                (all.len(), middle, [(middle, line[0]), (middle, line[1])])
            }
        })
    }

    fn lengths_held(&self, size: Size) -> Vec<(Message, Point)> {
        let id = match self.selected.first() {
            Some(id) if self.selected.len() == 1 && self.tool.is_none() => *id,
            _ => return vec![],
        };
        let mark = self.plan.marks.iter().find(|(mark, _)| *mark == id);
        let Some((_, Mark::Dimension(d))) = mark else {
            return vec![];
        };
        let view = self.transform(size);
        let points: Vec<_> = d.points.iter().map(|p| view.to_screen(*p, size)).collect();
        let (first, last) = (points[0], points[points.len() - 1]);
        let along = (last - first) * (1.0 / first.distance(last).max(1e-3));
        let below = iced::Vector::new(-along.y, along.x) * 14.0;
        let mut holds = vec![];
        for (i, pair) in d.references.windows(2).enumerate() {
            // The two sides of one thing are as far apart as they are.
            if !d.is_equal && pair[0].element != pair[1].element {
                let on = d.locked.get(i) == Some(&true);
                let place = mid(points[i], points[i + 1]) + below;
                holds.push((Message::Lock(id, [pair[0], pair[1]], on), place));
            }
        }
        if d.lengths.len() > 1 {
            holds.push((Message::Equal(id, d.is_equal), last + along * 26.0));
        }
        holds
    }

    /// The one at a place, as a message that turns it the other way.
    fn hold_at(&self, at: Point, size: Size) -> Option<(Message, Point)> {
        let mut holds = self.holds(size).into_iter();
        let (message, place) = holds.find(|(_, p)| p.distance(at) <= 10.0)?;
        let turned = match message {
            Message::Lock(id, between, on) => Message::Lock(id, between, !on),
            Message::Equal(id, on) => Message::Equal(id, !on),
            other => other,
        };
        Some((turned, place))
    }

    /// The distance whose number is at a place, and whether it is the mark for
    /// keeping it that is there.
    fn gauge_at(&self, at: Point, size: Size) -> Option<(Gauge, Point, bool)> {
        let view = self.transform(size);
        self.gauges(size).into_iter().find_map(|gauge| {
            let middle = gauge_place(&gauge, view, size, self.plan.scale);
            let is_in = |p: Point, reach: Size| {
                (at.x - p.x).abs() <= reach.width && (at.y - p.y).abs() <= reach.height
            };
            let keeps = gauge.dimension.is_none() && gauge.references.is_some();
            let keep = Point::new(middle.x, middle.y + KEEP);
            if is_in(middle, NUMBER) {
                return Some((gauge, middle, false));
            }
            (keeps && is_in(keep, Size::new(9.0, 7.0))).then_some((gauge, keep, true))
        })
    }

    /// Where the crop is on the screen: left, top, right and bottom.
    fn crop_on_screen(&self, size: Size) -> Option<[f32; 4]> {
        let [low, high] = self.plan.crop.filter(|_| !self.plan.hides_crop)?;
        let view = self.transform(size);
        let (a, b) = (view.to_screen(low, size), view.to_screen(high, size));
        Some([a.x, b.y, b.x, a.y])
    }

    /// Every corner of its outline there, if it is no rectangle.
    fn shape_on_screen(&self, size: Size) -> Option<Vec<Point>> {
        let view = self.transform(size);
        let shape = self.plan.shape.as_ref()?;
        Some(shape.iter().map(|q| view.to_screen(*q, size)).collect())
    }

    /// The edge of the crop whose handle is at a place. Tools come first.
    fn edge_at(&self, at: Point, size: Size) -> Option<usize> {
        let crop = self.crop_on_screen(size).filter(|_| self.tool.is_none())?;
        match self.shape_on_screen(size) {
            Some(corners) => cropping::nearest_corner(&corners, at),
            None => cropping::nearest(crop, at, size),
        }
    }

    /// What of the walkthrough beside it can be dragged from a place.
    fn walk_at(&self, at: Point, size: Size) -> Option<Hold> {
        let trail = self.trail.as_ref().filter(|_| self.tool.is_none())?;
        let view = self.transform(size);
        let near = |p: Point| p.distance(at) <= REACH;
        if let Some(i) = trail.at
            && near(sight_end(trail, view, size))
        {
            return Some(Hold::Sight(i));
        }
        let is_near = |i: &usize| near(view.to_screen(trail.stops[*i], size));
        // Of two in one place, the one that the camera is at.
        let here = trail.at.filter(is_near);
        let i = here.or_else(|| (0..trail.stops.len()).find(is_near))?;
        Some(Hold::Stop(i))
    }

    /// The callout that was chosen, and where it is on the screen.
    fn callout_on_screen(&self, size: Size) -> Option<(&Callout, [f32; 4])> {
        let is_free = self.tool.is_none() && self.selected.is_empty();
        let callout = self.plan.chosen_callout().filter(|_| is_free)?;
        Some((callout, callout.on_screen(self.transform(size), size)))
    }

    /// What of the callout that was chosen would be dragged from a place.
    fn callout_edge_at(&self, at: Point, size: Size, pointer: Pointer) -> Option<usize> {
        let (callout, edges) = self.callout_on_screen(size)?;
        let whole = || {
            let under = self.plan.callout_at(pointer)?;
            (under.id == callout.id).then_some(callouts::WHOLE)
        };
        cropping::nearest(edges, at, size).or_else(whole)
    }

    /// What a double click would open.
    fn opens(&self, pointer: Pointer) -> Option<ElementId> {
        let first = self.plan.pickable(pointer).first().copied();
        let stands_for_one = |id: &ElementId| {
            let mut lines = self.plan.lines.iter();
            let refers = || {
                matches!(
                    self.doc.draft(*id),
                    Some(paramaxis_core::Draft::Reference { to: Some(_), .. })
                )
            };
            lines.any(|l| l.id == *id && l.category == Category::Sections) || refers()
        };
        match first {
            Some(id) => Some(id).filter(stands_for_one),
            None => Some(self.plan.callout_at(pointer)?.id),
        }
    }

    /// What dragging from a point moves, rather than drawing a box.
    fn held_at(&self, pointer: Pointer, state: &State) -> Option<ElementId> {
        if Choice::from(state.modifiers) != Choice::Replace {
            return None;
        }
        let under = self.plan.pickable(pointer);
        let held = under.iter().find(|id| self.selected.contains(id));
        let first = under.first().filter(|_| self.plan.selecting.drags);
        held.or(first).copied()
    }

    fn pointer(&self, state: &State, at: Point, size: Size) -> Pointer {
        let transform = self.transform(size);
        Pointer {
            at: transform.to_model(at, size),
            reach: f64::from(REACH) * transform.scale,
            orthogonal: state.modifiers.shift(),
        }
    }
}

impl canvas::Program<Message> for Canvas<'_> {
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
        match *event {
            Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                state.modifiers = modifiers;
                self.tool?;
                publish(Message::Pointer(self.pointer(state, inside?, size)))
            }
            Event::Mouse(mouse::Event::ButtonPressed(button)) => {
                let at = inside?;
                if button == mouse::Button::Left
                    && let Some(edge) = self.edge_at(at, size)
                {
                    state.edge = Some(edge);
                    return Some(canvas::Action::capture());
                }
                if button == mouse::Button::Left
                    && let Some(message) = self.bubble_at(at, size)
                {
                    return publish(message).map(canvas::Action::and_capture);
                }
                if button == mouse::Button::Left
                    && let Some((id, end)) = self.grip_at(at, size)
                {
                    state.grip = Some((id, end, at));
                    return Some(canvas::Action::capture());
                }
                if button == mouse::Button::Left
                    && let Some((_, shape)) = self.note()
                    && let Some(held) = notes::held_at(
                        shape,
                        self.plan.scale.into(),
                        (self.transform(size), size),
                        at,
                    )
                {
                    state.note = Some(held);
                    return Some(canvas::Action::capture());
                }
                if button == mouse::Button::Left
                    && let Some((message, _)) = self.hold_at(at, size)
                {
                    return publish(message).map(canvas::Action::and_capture);
                }
                if button == mouse::Button::Left
                    && let Some((gauge, place, keeps)) = self.gauge_at(at, size)
                {
                    let gauge = Box::new(gauge);
                    let message = match keeps {
                        true => Message::KeepGauge(gauge),
                        false => Message::Gauge(gauge, place),
                    };
                    return publish(message).map(canvas::Action::and_capture);
                }
                if button == mouse::Button::Left && self.tool.is_none() {
                    let now = Instant::now();
                    let is_double = state.last.take().is_some_and(|(then, place)| {
                        now - then < DOUBLE_CLICK && place.distance(at) < BOX_THRESHOLD
                    });
                    state.last = (!is_double).then_some((now, at));
                    let pointer = self.pointer(state, at, size);
                    if let Some(hold) = self.walk_at(at, size) {
                        state.walk = Some((hold, at, None));
                        return Some(canvas::Action::capture());
                    }
                    if is_double && let Some(trail) = &self.trail {
                        let (off, frame) = trail.nearest(pointer.at);
                        if off <= pointer.reach / 2.0 {
                            return publish(Message::WalkSplit(trail.id, frame))
                                .map(canvas::Action::and_capture);
                        }
                    }
                    if is_double && let Some(id) = self.opens(pointer) {
                        return publish(Message::Opened(id)).map(canvas::Action::and_capture);
                    }
                    if let Some(edge) = self.callout_edge_at(at, size, pointer) {
                        state.callout = Some((edge, pointer.at));
                        return Some(canvas::Action::capture());
                    }
                    // Whether this is a click or a box is not known until it ends.
                    state.press = Some(at);
                    return Some(canvas::Action::capture());
                }
                if button == mouse::Button::Left {
                    let pointer = self.pointer(state, at, size);
                    let choice = Choice::from(state.modifiers);
                    let message = Message::Clicked(pointer, self.transform(size), choice);
                    return publish(message).map(canvas::Action::and_capture);
                }
                state.pan = Some(Drag::new(button, cursor.position()?));
                Some(canvas::Action::capture())
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if state.edge.is_some() =>
            {
                state.edge = None;
                publish(Message::Cropped).map(canvas::Action::and_capture)
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if state.walk.is_some() =>
            {
                let (hold, _, to) = state.walk.take()?;
                let id = self.trail.as_ref()?.id;
                publish(Message::Walk(id, hold, to)).map(canvas::Action::and_capture)
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if state.callout.is_some() =>
            {
                state.callout = None;
                publish(Message::CalloutMoved).map(canvas::Action::and_capture)
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if state.note.is_some() =>
            {
                let (id, shape) = self.note()?;
                match state.note.take()?.done(shape, self.plan.scale.into()) {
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
                if state.grip.is_some() =>
            {
                let (id, end, from) = state.grip.take()?;
                let at = cursor.position_from(bounds.position())?;
                if from.distance(at) < BOX_THRESHOLD {
                    return Some(canvas::Action::request_redraw());
                }
                if self.section().is_some() {
                    let view = self.transform(size);
                    let step = self.step(size);
                    let message = Message::Jogged(id, end, view.to_model(at, size), step);
                    return publish(message).map(canvas::Action::and_capture);
                }
                if end >= CORNERS {
                    let corner = end - CORNERS;
                    let message =
                        Message::Cornered(id, corner, self.cornered(id, corner, at, size)?);
                    return publish(message).map(canvas::Action::and_capture);
                }
                if end >= NAMES {
                    let message =
                        Message::Elbow(id, end - NAMES, self.bent(id, end - NAMES, at, size)?);
                    return publish(message).map(canvas::Action::and_capture);
                }
                let to = self.gripped(id, end, at, size)?;
                publish(Message::Stretched(id, end, to)).map(canvas::Action::and_capture)
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Escape),
                ..
            }) if state.grip.is_some() => {
                state.grip = None;
                Some(canvas::Action::request_redraw().and_capture())
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) if state.grip.is_some() => {
                Some(canvas::Action::request_redraw())
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.dragging => {
                state.dragging = false;
                let at = cursor.position_from(bounds.position())?;
                publish(Message::Dropped(self.pointer(state, at, size)))
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if state.press.is_some() =>
            {
                let start = state.press.take()?;
                let end = cursor.position_from(bounds.position())?;
                let choice = Choice::from(state.modifiers);
                let view = self.transform(size);
                let pointer = self.pointer(state, start, size);
                let callout = self.plan.callout_at(pointer);
                let is_bare = || self.plan.pickable(pointer).is_empty();
                publish(if start.distance(end) >= BOX_THRESHOLD {
                    Message::Boxed {
                        from: view.to_model(start, size),
                        to: view.to_model(end, size),
                        crossing: end.x < start.x,
                        choice,
                    }
                } else if let Some(callout) = callout.filter(|_| is_bare()) {
                    Message::Callout(Some(callout.id))
                } else {
                    Message::Clicked(pointer, view, choice)
                })
            }
            Event::Mouse(mouse::Event::ButtonReleased(button))
                if state.pan.as_ref().is_some_and(|d| d.button() == button) =>
            {
                let Some(at) = state.pan.take()?.clicked() else {
                    return Some(canvas::Action::capture());
                };
                let local = at - (bounds.position() - Point::ORIGIN);
                let pointer = self.pointer(state, local, size);
                let under = self.plan.pickable(pointer);
                let callout = self.plan.callout_at(pointer).filter(|_| under.is_empty());
                if let Some(callout) = callout.filter(|_| self.tool.is_none()) {
                    return publish(Message::CalloutMenu(callout.id, at))
                        .map(canvas::Action::and_capture);
                }
                publish(Message::Menu(under.first().copied(), at)).map(canvas::Action::and_capture)
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                if let Some(edge) = state.edge {
                    let view = self.transform(size);
                    let at = position - (bounds.position() - Point::ORIGIN);
                    let to = view.to_model(at, size);
                    let shape = self.plan.shape.as_ref();
                    let crop = cropping::dragged(self.plan.crop?, shape, edge, to);
                    return publish(Message::CropTo(crop, view));
                }
                if let Some(held) = &mut state.note {
                    let at = position - (bounds.position() - Point::ORIGIN);
                    held.drag(at, self.transform(size).to_model(at, size));
                    return Some(canvas::Action::request_redraw().and_capture());
                }
                if let Some((_, from, to)) = &mut state.walk {
                    let at = position - (bounds.position() - Point::ORIGIN);
                    if to.is_some() || from.distance(at) >= BOX_THRESHOLD {
                        *to = Some(self.transform(size).to_model(at, size));
                    }
                    return Some(canvas::Action::request_redraw().and_capture());
                }
                if let Some((edge, from)) = state.callout {
                    let (callout, _) = self.callout_on_screen(size)?;
                    let view = self.transform(size);
                    let to = view.to_model(position - (bounds.position() - Point::ORIGIN), size);
                    state.callout = Some((edge, to));
                    let part = callout.dragged(edge, from, to);
                    return publish(Message::CalloutTo(callout.id, part, view));
                }
                if let Some(drag) = &mut state.pan {
                    let moved = drag.moved(position)?;
                    let view = self.transform(size).panned(moved);
                    return publish(Message::ViewChanged(view));
                }
                if let Some(start) = state.press
                    && let Some(at) = inside
                    && start.distance(at) >= BOX_THRESHOLD
                    && let Some(id) = self.held_at(self.pointer(state, start, size), state)
                {
                    state.press = None;
                    state.dragging = true;
                    let from = self.pointer(state, start, size);
                    return publish(Message::Grabbed(id, from, self.transform(size)));
                }
                if state.press.is_some() {
                    return Some(canvas::Action::request_redraw());
                }
                if self.tool.is_some() {
                    return publish(Message::Pointer(self.pointer(state, inside?, size)));
                }
                let under = inside.map(|at| self.plan.pickable(self.pointer(state, at, size)));
                let under = under.unwrap_or_default();
                (under != self.plan.candidates)
                    .then(|| canvas::Action::publish(Message::Hovered(under)))
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let view = self.transform(size).scrolled(delta, inside?, size);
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
        let view = self.transform(size);
        // By itself, as a frame puts what is clipped under all else in it.
        let mut sheet = Frame::new(renderer, size);
        sheet.fill_rectangle(Point::ORIGIN, size, tone(SHEET));
        let walls = self.plan.drawing.draw(renderer, size, |frame| {
            let whole = Rectangle::with_size(size);
            let region = self.plan.crop.map_or(Some(whole), |crop| {
                let [a, _, b, _] = corners(crop).map(|q| view.to_screen(q, size));
                let shown = Rectangle::new(Point::new(a.x, b.y), Size::new(b.x - a.x, a.y - b.y));
                whole.intersection(&shown)
            });
            // Drawn as if there were no crop, and then only some of it kept.
            // Notes and tags that start inside the crop, if there is one.
            let crop = self.plan.crop;
            let starts_inside = |mark: &Mark| {
                let at = match mark {
                    Mark::Note(n) => n.note.at,
                    Mark::Tag { at, .. } => *at,
                    _ => return false,
                };
                crop.is_some_and(|[low, high]| {
                    (low.x..=high.x).contains(&at.x) && (low.y..=high.y).contains(&at.y)
                })
            };
            let draw = |frame: &mut Frame, view: Transform| {
                let size = frame.size();
                for room in &self.plan.rooms {
                    if let Some((space, fill)) = self.plan.fill_in(room) {
                        fill_region(frame, space, view, rgb(fill.color));
                    }
                }
                let plan = self.plan;
                let filled = plan.rooms.iter().filter_map(|room| plan.fill_in(room));
                let filled = filled.filter(|(_, fill)| fill.hatch != Hatch::None);
                let filled = filled.map(|(space, fill)| {
                    let loops = std::iter::once(&space.outline).chain(&space.islands);
                    (loops.cloned().collect(), fill.hatch)
                });
                draw_hatches(frame, filled, &plan.patterns, view, f64::from(plan.scale));
                for (id, cloud) in &plan.clouds {
                    draw_cloud(frame, cloud, view, plan.ink(*id, SCAN).color());
                }
                for placed in &plan.drawings {
                    draw_imported(frame, placed, view, plan.looks.get(&placed.id).copied());
                }
                // Floors with a colour go under it, and otherwise all that is
                // here is over it.
                if let Some(under) = &plan.under {
                    for slab in plan.slabs.iter().filter(|s| s.category.is_slab()) {
                        if let Some(fill) = plan.fill_of(slab) {
                            fill_slab(frame, slab, view, plan.shade(fill));
                        }
                    }
                    under.draw(frame, view);
                }
                for slab in &plan.slabs {
                    let ink = plan.ink(slab.id, INK);
                    let part_ink = |part| plan.slab_ink(slab.id, part, INK);
                    let is_filled = plan.under.is_some() && slab.category.is_slab();
                    match plan.thin.get(&slab.id) {
                        Some(middle) => {
                            let path = path_of(*middle, view, frame.size());
                            frame.stroke(&path, ink.stroke(1.5));
                        }
                        None => draw_slab(
                            frame,
                            slab,
                            view,
                            (&part_ink, &plan.linework),
                            plan.fill_of(slab)
                                .filter(|_| !is_filled)
                                .map(|f| plan.shade(f)),
                        ),
                    }
                    if let Some(laid) = plan.faces.get(&slab.id) {
                        draw_face(frame, slab, laid, plan, view);
                    }
                }
                for room in &plan.rooms {
                    let bare = plan.style.is_colored();
                    draw_room(frame, room, view, plan.ink(room.id, INK).color(), bare);
                }
                draw_walls(frame, plan, view);
                for wire in &plan.wires {
                    let points = wire.iter().map(|q| view.to_screen(*q, size));
                    let points: Vec<_> = points.collect();
                    let path = Path::new(|path| {
                        path.move_to(points[0]);
                        points[1..].iter().for_each(|q| path.line_to(*q));
                    });
                    let dashed = Stroke {
                        line_dash: LineDash {
                            segments: &[8.0, 4.0],
                            offset: 0,
                        },
                        ..stroke(FAINT, 1.0)
                    };
                    frame.stroke(&path, dashed);
                }
                for line in &plan.lines {
                    let color = match line.category {
                        Category::RoomSeparation => SEPARATOR,
                        Category::ReferencePlanes => REFERENCE,
                        Category::ScopeBoxes => SCOPE,
                        Category::AreaBoundaries => BOUNDARY,
                        Category::PropertyLines => PROPERTY,
                        Category::PathsOfTravel => TRAVEL,
                        Category::GroundAreas => INK,
                        _ => FAINT,
                    };
                    if matches!(line.category, Category::Lines | Category::ModelText) {
                        draw_model_line(frame, line, view, plan.ink(line.id, INK));
                        continue;
                    }
                    let color = plan.ink(line.id, color);
                    draw_line(frame, NamedLine::of(line), view, color);
                }
                for (id, mark) in &plan.marks {
                    // Writing that starts inside is drawn whole, after.
                    if starts_inside(mark) {
                        continue;
                    }
                    mark.draw(frame, view, plan.scale, plan.ink(*id, INK));
                }
                for callout in &plan.callouts {
                    callout.draw(frame, view, plan.scale);
                }
                if let Some(at) = plan.survey {
                    survey_mark(at, f64::from(plan.scale)).draw(frame, view, plan.scale, INK);
                }
            };
            match (self.plan.crop, region) {
                (None, _) => draw(frame, view),
                (Some(_), None) => {}
                (Some(_), Some(region)) => {
                    frame.with_clip(region, |frame| {
                        // What is drawn takes the frame for the whole view, so it
                        // gets one that is centred on what is kept.
                        frame.translate(region.position() - Point::ORIGIN);
                        let centre = view.to_model(region.center(), size);
                        draw(frame, Transform { centre, ..view });
                    });
                    let shape = self.shape_on_screen(size);
                    if let Some(corners) = &shape {
                        cropping::cover_round(frame, region, corners, tone(SHEET));
                    }
                    if !self.plan.hides_crop {
                        let path = match &self.plan.shape {
                            Some(shape) => outline(shape, view, size),
                            None => Path::rectangle(region.position(), region.size()),
                        };
                        frame.stroke(&path, dashed(FAINT));
                    }
                    // As in print.
                    for (id, mark) in self.plan.marks.iter().filter(|(_, m)| starts_inside(m)) {
                        mark.draw(frame, view, self.plan.scale, self.plan.ink(*id, INK));
                    }
                }
            }
            draw_key(frame, self.plan);
        });

        let mut overlay = Frame::new(renderer, size);
        if let Some(crop) = self.crop_on_screen(size).filter(|_| self.tool.is_none()) {
            let near = cursor.position_in(bounds);
            let near = state.edge.or(near.and_then(|at| self.edge_at(at, size)));
            let colors = (tone(ACCENT), tone(SHEET));
            match self.shape_on_screen(size) {
                Some(corners) => cropping::draw_corners(&mut overlay, &corners, colors, near),
                None => cropping::draw_handles(&mut overlay, crop, colors, near),
            }
        }
        if let Some((_, edges)) = self.callout_on_screen(size) {
            let near = cursor.position_in(bounds);
            let near = near.and_then(|at| cropping::nearest(edges, at, size));
            callouts::draw_chosen(&mut overlay, edges, state.callout.map(|c| c.0).or(near));
        }
        let strength = |id: &ElementId| {
            if self.selected.contains(id) {
                Some(0.4)
            } else if self.plan.hovered() == Some(*id) && self.tool.is_none() {
                Some(0.15)
            } else {
                None
            }
        };
        let mut highlight = |points: &[Point2], strength| {
            let outline = outline(points, view, size);
            overlay.fill(&outline, tone(ACCENT.scale_alpha(strength)));
            overlay.stroke(&outline, stroke(ACCENT, 1.5));
        };
        let under = self.plan.under.as_ref();
        for wall in self
            .plan
            .walls
            .iter()
            .chain(under.iter().flat_map(|u| &u.walls))
        {
            if let Some(strength) = strength(&wall.id) {
                wall.outlines.iter().for_each(|o| highlight(o, strength));
            }
            for opening in &wall.openings {
                if let Some(strength) = strength(&opening.id) {
                    highlight(&opening.outline(), strength);
                }
            }
        }
        let lit = |id| strength(&id).is_some();
        let lines: Vec<_> = self.plan.lines.iter().filter(|l| lit(l.id)).collect();
        for slab in self
            .plan
            .slabs
            .iter()
            .chain(under.iter().flat_map(|u| &u.slabs))
        {
            if let Some(strength) = strength(&slab.id) {
                slab.loops.iter().for_each(|l| highlight(l, strength / 2.0));
            }
        }
        for (id, cloud) in &self.plan.clouds {
            if strength(id).is_some() {
                draw_cloud(&mut overlay, cloud, view, ACCENT);
            }
        }
        for placed in &self.plan.drawings {
            if strength(&placed.id).is_some() {
                draw_imported(&mut overlay, placed, view, Some(ACCENT.into()));
            }
        }
        for (id, mark) in &self.plan.marks {
            if strength(id).is_some() {
                mark.draw(&mut overlay, view, self.plan.scale, ACCENT);
            }
        }
        if let Some((_, shape)) = self.note() {
            notes::draw_holds(
                &mut overlay,
                shape,
                self.plan.scale,
                view,
                state.note.as_ref(),
            );
        }
        for room in &self.plan.rooms {
            let Some(strength) = strength(&room.id) else {
                continue;
            };
            if let Some(space) = room.enclosure() {
                fill_region(
                    &mut overlay,
                    space,
                    view,
                    ACCENT.scale_alpha(strength / 2.0),
                );
            }
            draw_room(&mut overlay, room, view, ACCENT, false);
        }
        for line in lines {
            if matches!(line.category, Category::Lines | Category::ModelText) {
                draw_model_line(&mut overlay, line, view, ACCENT.into());
                continue;
            }
            draw_line(&mut overlay, NamedLine::of(line), view, ACCENT.into());
        }
        if let Some(work) = &self.plan.work {
            work.draw_in_plan(&mut overlay, self.plan.built(), view);
        }
        if let Some(trail) = &self.trail {
            let dragged = match state.walk {
                Some((hold, _, Some(to))) => Some(trail.dragged(hold, to)),
                _ => None,
            };
            let near = cursor.position_in(bounds);
            let near = near.and_then(|at| self.walk_at(at, size));
            let near = state.walk.map(|w| w.0).or(near);
            draw_trail(&mut overlay, dragged.as_ref().unwrap_or(trail), view, near);
        }
        match self.tool {
            Some(Tool::Wall(tool)) => draw_wall_tool(&mut overlay, tool, view),
            Some(Tool::Modify(tool)) => draw_modify(&mut overlay, tool, view),
            Some(Tool::Opening(tool)) => draw_opening_tool(&mut overlay, tool, view),
            Some(Tool::Dimension(tool)) => {
                for line in tool.picked(self.doc).iter().chain(&tool.under()) {
                    overlay.stroke(&path_of(*line, view, size), stroke(ACCENT, 3.0));
                }
                if let Some(shape) = tool.preview() {
                    draw_dimensions(&mut overlay, shape, view, self.plan.scale, ACCENT);
                }
            }
            Some(Tool::Through(pick)) => {
                let picked = [pick.main, pick.over];
                let slabs = self.plan.slabs.iter();
                let slabs = slabs.filter(|s| picked.contains(&Some(s.id)));
                for outline in slabs.flat_map(|s| &s.loops) {
                    let sides = outline.iter().zip(outline.iter().cycle().skip(1));
                    for (a, b) in sides {
                        let side = path_of(Line2::new(*a, *b), view, size);
                        overlay.stroke(&side, stroke(ACCENT, 3.0));
                    }
                }
            }
            Some(Tool::Tag(crate::tool::TagTool {
                to: Some(to),
                target,
                ..
            })) => {
                let from = self.doc.tag_at(*to, PasteOn::Plan(self.plan.id));
                let onto = target.and_then(|(target, _)| self.doc.anchor(target));
                if let (Some(from), Some(onto)) = (from, onto) {
                    let line = path_of(Line2::new(from, onto), view, size);
                    overlay.stroke(&line, stroke(ACCENT, 1.5));
                }
            }
            Some(Tool::Tag(tool)) => {
                if let Some((target, at)) = tool.target {
                    let category = self.doc.category(target).unwrap_or(Category::Walls);
                    let mark = Mark::Tag {
                        at,
                        text: "?".into(),
                        category,
                        leaders: self
                            .doc
                            .anchor(target)
                            .filter(|_| tool.leader)
                            .map(|anchor| TagEnd {
                                of: target,
                                anchor,
                                line: TagLine::default(),
                            })
                            .into_iter()
                            .collect(),
                        angle: self.doc.tag_angle(tool.turn, target),
                        arrow: self.doc.tag_arrow(self.doc.tag_type_for(target)),
                    };
                    mark.draw(&mut overlay, view, self.plan.scale, ACCENT);
                }
            }
            Some(Tool::Note(tool)) => {
                let writing = notes::preview(self.doc, tool);
                if let Some(note) = writing.filter(|_| tool.side().is_none()) {
                    let mark = Mark::Note(note);
                    mark.draw(&mut overlay, view, self.plan.scale, ACCENT);
                }
            }
            Some(Tool::Draft(tool, _)) => {
                for line in tool.picked() {
                    overlay.stroke(&path_of(line, view, size), stroke(ACCENT, 3.0));
                }
                if let Some(drawn) = tool.preview().filter(|_| tool.shows_on(None)) {
                    let mark = Mark::Drawn(Category::DetailLines, drawn.clone());
                    mark.draw(&mut overlay, view, self.plan.scale, ACCENT);
                }
                if let Some((at, shown)) = tool.readout().filter(|_| tool.shows_on(None)) {
                    let at = view.to_screen(at, size);
                    label(&mut overlay, shown, Point::new(at.x, at.y - 22.0), ACCENT);
                }
                if let Some(snap) = tool.snap() {
                    draw_snap(&mut overlay, snap, view);
                }
            }
            Some(Tool::Eye(tool)) => {
                let points = tool.preview();
                for side in points.windows(2) {
                    let line = Line2::new(side[0], side[1]);
                    overlay.stroke(&path_of(line, view, size), stroke(ACCENT, 2.0));
                }
                for at in &points {
                    let dot = Path::circle(view.to_screen(*at, size), 3.5);
                    overlay.fill(&dot, tone(ACCENT));
                }
                if let Some(snap) = tool.snap() {
                    draw_snap(&mut overlay, snap, view);
                }
            }
            Some(Tool::ModelLine(tool)) => {
                for side in tool.preview(self.doc).windows(2) {
                    let line = Line2::new(side[0].0, side[1].0);
                    overlay.stroke(&path_of(line, view, size), stroke(ACCENT, 2.0));
                }
                if let Some((at, shown)) = tool.readout(self.doc).map(|((at, _), s)| (at, s)) {
                    let at = view.to_screen(at, size);
                    label(&mut overlay, shown, Point::new(at.x, at.y - 22.0), ACCENT);
                }
                if let Some(snap) = tool.snap() {
                    draw_snap(&mut overlay, snap, view);
                }
            }
            Some(Tool::Text(tool)) => {
                for [(a, _), (b, _)] in tool.preview().iter().flat_map(|s| &s.strokes) {
                    let line = Line2::new(*a, *b);
                    overlay.stroke(&path_of(line, view, size), stroke(ACCENT, 1.2));
                }
                if let Some(snap) = tool.snap() {
                    draw_snap(&mut overlay, snap, view);
                }
            }
            Some(Tool::Stair(tool)) => {
                if let Some(shape) = tool.preview() {
                    draw_parts(&mut overlay, shape, view);
                }
                if let Some((at, shown)) = tool.readout() {
                    let at = view.to_screen(*at, size);
                    label(
                        &mut overlay,
                        shown.clone(),
                        Point::new(at.x, at.y - 22.0),
                        ACCENT,
                    );
                }
                if let Some(snap) = tool.snap() {
                    draw_snap(&mut overlay, snap, view);
                }
            }
            Some(Tool::Structure(tool)) => {
                if let Some(shape) = tool.preview() {
                    draw_parts(&mut overlay, shape, view);
                }
                if let Some((at, shown)) = tool.readout() {
                    let at = view.to_screen(*at, size);
                    let at = Point::new(at.x, at.y - 22.0);
                    label(&mut overlay, shown.clone(), at, ACCENT);
                }
                if let Some(snap) = tool.snap() {
                    draw_snap(&mut overlay, snap, view);
                }
            }
            Some(Tool::Run(tool)) => {
                for shape in tool.preview() {
                    draw_parts(&mut overlay, shape, view);
                }
                if let Some((at, shown)) = tool.readout() {
                    let at = view.to_screen(*at, size);
                    let at = Point::new(at.x, at.y - 22.0);
                    label(&mut overlay, shown.clone(), at, ACCENT);
                }
                if let Some(snap) = tool.snap() {
                    draw_snap(&mut overlay, snap, view);
                }
            }
            Some(Tool::Railing(tool)) => {
                for line in tool.preview() {
                    overlay.stroke(&path_of(line, view, size), stroke(ACCENT, 2.5));
                }
                if let Some(snap) = tool.snap() {
                    draw_snap(&mut overlay, snap, view);
                }
            }
            Some(Tool::Site(tool)) => {
                for line in tool.preview() {
                    overlay.stroke(&path_of(line, view, size), stroke(ACCENT, 2.5));
                }
                if let Some(snap) = tool.snap() {
                    draw_snap(&mut overlay, snap, view);
                }
            }
            Some(Tool::Component(tool)) => {
                if let Some(shape) = tool.preview() {
                    draw_parts(&mut overlay, shape, view);
                }
                if let Some(snap) = tool.snap() {
                    draw_snap(&mut overlay, snap, view);
                }
            }
            Some(Tool::Hole(tool, _)) => draw_hole_tool(&mut overlay, tool, view),
            // One on an elevation or a section is drawn there.
            Some(Tool::Sketch(sketch)) if sketch.side().is_some() => {}
            Some(Tool::Sketch(sketch)) => draw_sketch(&mut overlay, sketch, view),
            Some(Tool::Line(tool)) => draw_line_tool(&mut overlay, tool, view),
            Some(Tool::Level(_) | Tool::Curtain(_)) => {}
            Some(Tool::Linework(tool)) => {
                tool.draw(
                    &mut overlay,
                    EdgeView::Plan(self.plan.id),
                    &self.plan.linework,
                    |q| view.to_screen(p(q[0], q[1]), size),
                );
            }
            Some(Tool::Join(tool)) => {
                let picked = tool.picked(self.doc).map(|c| (c, 2.5));
                let under = tool.under().map(|c| (c.clone(), 1.5));
                for (corner, width) in under.into_iter().chain(picked) {
                    if let Some(walls) = corner.crossing {
                        // The one that runs through, as far as it goes.
                        let through = self.doc.runs_through(walls);
                        let through = self.plan.walls.iter().filter(|w| Some(w.id) == through);
                        for face in through.flat_map(|w| w.faces) {
                            overlay.stroke(&path_of(face, view, size), stroke(ACCENT, width));
                        }
                        continue;
                    }
                    let widths = corner.ends.iter();
                    let widths = widths.filter_map(|(id, _)| self.doc.wall_geometry(*id).ok());
                    let half = widths.map(|g| g.width).fold(0.0, f64::max) * 0.8;
                    let Point2 { x, y } = corner.at;
                    let square = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                        .map(|(i, j)| Point2::new(x + i * half, y + j * half));
                    for i in 0..4 {
                        let side = Line2::new(square[i], square[(i + 1) % 4]);
                        overlay.stroke(&path_of(side, view, size), stroke(ACCENT, width));
                    }
                }
            }
            Some(Tool::Paste(tool)) => {
                let on = PasteOn::Plan(self.plan.id);
                tool.draw(&mut overlay, view, on, self.plan.scale);
            }
            Some(Tool::Group(kind)) => {
                let pointer = cursor.position_in(bounds).map(|p| view.to_model(p, size));
                let copy = self.doc.copies_of(*kind).first().copied();
                if let Some(at) = pointer
                    && let Some(group) = copy.and_then(|g| self.doc.group(g).ok())
                {
                    let (dx, dy) = (at.x - group.position.x, at.y - group.position.y);
                    let move_by = |q: Point2| Point2::new(q.x + dx, q.y + dy);
                    let walls = group.members().iter();
                    let walls = walls.filter_map(|id| self.doc.wall_geometry(*id).ok());
                    for face in walls.flat_map(|g| [g.exterior_face, g.interior_face]) {
                        let moved = Line2::arc(move_by(face.start), move_by(face.end), face.bulge);
                        overlay.stroke(&path_of(moved, view, size), stroke(ACCENT, 1.5));
                    }
                }
            }
            Some(Tool::Room(tool)) => {
                if let Some(region) = &tool.region {
                    fill_region(&mut overlay, region, view, ACCENT.scale_alpha(0.2));
                }
            }
            None => {}
        }
        for gauge in self.gauges(size) {
            draw_gauge(&mut overlay, &gauge, view, self.plan.scale);
        }
        self.draw_grips(&mut overlay, state, cursor.position_from(bounds.position()));
        for (from, to) in self.array(size).into_iter().flat_map(|(.., lines)| lines) {
            overlay.stroke(&Path::line(from, to), stroke(ACCENT, 1.0));
            overlay.fill(&Path::circle(to, 2.5), tone(ACCENT));
        }
        for (message, place) in self.holds(size) {
            draw_hold(&mut overlay, &message, place);
        }
        if let (Some(start), Some(end)) = (state.press, cursor.position_from(bounds.position()))
            && start.distance(end) >= BOX_THRESHOLD
        {
            draw_box(&mut overlay, start, end);
        }
        vec![sheet.into_geometry(), walls, overlay.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        state: &State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        let over = cursor.position_in(bounds);
        let over = over.and_then(|at| {
            let size = bounds.size();
            let callout = || self.callout_edge_at(at, size, self.pointer(state, at, size));
            let walk = || self.walk_at(at, size).map(|_| 0);
            let grip = || self.grip_at(at, size).map(|_| 0);
            let over = self.edge_at(at, size).or_else(walk).or_else(grip);
            over.or_else(callout)
        });
        let number = cursor.position_in(bounds);
        let number = number.filter(|_| state.press.is_none() && !state.dragging);
        if number.is_some_and(|at| {
            let size = bounds.size();
            self.gauge_at(at, size).is_some()
                || self.hold_at(at, size).is_some()
                || self.bubble_at(at, size).is_some()
        }) {
            return mouse::Interaction::Pointer;
        }
        match (&state.pan, self.tool) {
            _ if state.edge.is_some() || state.callout.is_some() || state.walk.is_some() => {
                mouse::Interaction::Grabbing
            }
            _ if state.grip.is_some() => mouse::Interaction::Grabbing,
            _ if over.is_some() => mouse::Interaction::Grab,
            (Some(_), _) => mouse::Interaction::Grabbing,
            (None, Some(_)) if cursor.is_over(bounds) => mouse::Interaction::Crosshair,
            _ => mouse::Interaction::default(),
        }
    }
}

/// Whether what is drawn on the screen is light on dark. Never asked of what
/// goes on paper.
static DARK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_dark(dark: bool) {
    DARK.store(dark, std::sync::atomic::Ordering::Relaxed);
}

pub fn is_dark() -> bool {
    DARK.load(std::sync::atomic::Ordering::Relaxed)
}

/// How a view draws something, as far as it is not as usual.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Ink {
    color: Option<Color>,
    pub pen: Pen,
    /// For the outline of what is cut.
    cut: Pen,
}

impl From<Color> for Ink {
    fn from(color: Color) -> Self {
        Self {
            color: Some(color),
            ..Self::default()
        }
    }
}

impl Ink {
    pub fn new(graphics: paramaxis_core::Graphics, pens: &Pens, kind: CategoryKind) -> Self {
        Self {
            color: ink_of(graphics),
            pen: Pen::of(&graphics, pens, kind, false),
            cut: Pen::of(&graphics, pens, kind, true),
        }
    }

    pub fn color(&self) -> Color {
        self.color.unwrap_or(INK)
    }

    /// The same line in another colour.
    pub fn colored(self, color: Color) -> Self {
        Self {
            color: Some(color),
            ..self
        }
    }

    /// For the outline of what is cut, whose own pen that is.
    pub fn cutting(self) -> Self {
        Self {
            pen: self.cut,
            ..self
        }
    }

    /// A line so many pixels wide, if nothing else is said.
    pub fn stroke(&self, width: f32) -> Stroke<'static> {
        // As wide beside the usual lines as it is on paper.
        let own = self.pen.width.map(|w| (w as f32 * 4.0).max(0.5));
        Stroke {
            line_dash: LineDash {
                segments: self.pen.pattern.unwrap_or(Dashes::SOLID).screen,
                offset: 0,
            },
            ..stroke(self.color(), own.unwrap_or(width))
        }
    }

    /// The same where dashes are usual.
    pub fn dashed(&self) -> Stroke<'static> {
        let line = self.stroke(1.0);
        match self.pen.pattern {
            Some(_) => line,
            None => Stroke {
                line_dash: dashed(INK).line_dash,
                ..line
            },
        }
    }
}

/// The colour that a view draws something in, if not the usual one.
pub fn ink_of(graphics: paramaxis_core::Graphics) -> Option<Color> {
    let color = graphics.color.map(|c| Color::from_rgb8(c.r, c.g, c.b));
    if !graphics.halftone {
        return color;
    }
    let color = color.unwrap_or(INK);
    let left = 1.0 - paramaxis_view::fade();
    let fade = |v: f32| 1.0 - (1.0 - v) * left;
    Some(Color::from_rgb(fade(color.r), fade(color.g), fade(color.b)))
}

/// A colour as it is on the screen: as given, or turned over for a dark canvas.
pub fn tone(color: Color) -> Color {
    match is_dark() {
        true => turned_over(color),
        false => color,
    }
}

/// White paper becomes dark and black ink light, while colours keep their hue
/// and are only made light enough to see.
fn turned_over(color: Color) -> Color {
    let (low, high) = (
        color.r.min(color.g).min(color.b),
        color.r.max(color.g).max(color.b),
    );
    if high - low < 0.12 {
        let light = 1.0 - (low + high) / 2.0;
        let v = 0.13 + 0.8 * light;
        return Color::from_rgba(v, v + 0.008, v + 0.025, color.a);
    }
    let light = 0.3 * color.r + 0.59 * color.g + 0.11 * color.b;
    // Pale fills would glare, and deep lines would be lost.
    let by = match light {
        l if l > 0.75 => {
            return Color::from_rgba(color.r * 0.4, color.g * 0.4, color.b * 0.4, color.a);
        }
        l => (0.62 - l).max(0.0),
    };
    let up = |v: f32| v + (1.0 - v) * by;
    Color::from_rgba(up(color.r), up(color.g), up(color.b), color.a)
}

/// A line on the screen.
pub fn stroke(color: Color, width: f32) -> Stroke<'static> {
    pen(tone(color), width)
}

/// A line in just the colour given, as on paper.
pub fn pen(color: Color, width: f32) -> Stroke<'static> {
    Stroke::default()
        .with_color(color)
        .with_width(width)
        // Mitred walls end in sharp points, which other joins would exaggerate.
        .with_line_join(LineJoin::Round)
}

pub fn outline(points: &[Point2], view: Transform, size: Size) -> Path {
    let points: Vec<_> = points.iter().map(|p| view.to_screen(*p, size)).collect();
    Path::new(|path| add_outline(path, &points))
}

pub fn add_outline(path: &mut canvas::path::Builder, points: &[Point]) {
    let next = points.iter().cycle().skip(1);
    let turn: f32 = points
        .iter()
        .zip(next)
        .map(|(a, b)| (b.x - a.x) * (b.y + a.y))
        .sum();
    path.move_to(points[0]);
    // All outlines run the same way round, or overlapping fills would cancel out.
    if turn < 0.0 {
        points[1..].iter().for_each(|p| path.line_to(*p));
    } else {
        points[1..].iter().rev().for_each(|p| path.line_to(*p));
    }
    path.close();
}

fn fill_region(frame: &mut Frame, region: &Enclosure, view: Transform, color: Color) {
    let size = frame.size();
    // Islands run the other way round, so they are left out of the fill.
    let path = Path::new(|path| {
        for points in std::iter::once(&region.outline).chain(&region.islands) {
            let mut points = points.iter().map(|p| view.to_screen(*p, size));
            if let Some(first) = points.next() {
                path.move_to(first);
                points.for_each(|p| path.line_to(p));
                path.close();
            }
        }
    });
    frame.fill(&path, tone(color));
}

/// What the colours mean, in the bottom left corner.
fn draw_key(frame: &mut Frame, plan: &Plan) {
    const ROW: f32 = 18.0;
    /// How large a millimetre on paper is in it.
    const PAPER: f64 = 3.7;
    let fills = &plan.key.fills;
    let titled = !fills.is_empty() && !plan.key.title.is_empty();
    let rows = fills.len() as f32 * ROW;
    let bottom = match plan.key.corner.is_upper() {
        true => 12.0 + rows + if titled { 18.0 } else { 0.0 },
        false => frame.height() - 12.0,
    };
    // As wide as its widest line, as they are written.
    let wide = |line: &str, size: f32| crate::drawing::width_of(line, f64::from(size)) as f32;
    let says = fills.iter().map(|f| 30.0 + wide(&f.says, 12.0));
    let title = titled.then(|| wide(&plan.key.title, 13.0));
    let width = says.chain(title).fold(0.0, f32::max);
    let left = match plan.key.corner.is_right() {
        true => frame.width() - 12.0 - width,
        false => 12.0,
    };
    let write = |frame: &mut Frame, content: &str, x: f32, y: f32, size: f32| {
        frame.fill_text(Text {
            content: content.into(),
            position: Point::new(x, y),
            color: tone(INK),
            size: size.into(),
            font: notes::font(Lettering::default()),
            align_y: alignment::Vertical::Center,
            ..Text::default()
        });
    };
    let top = bottom - rows;
    if titled {
        write(frame, &plan.key.title, left, top - 9.0, 13.0);
    }
    let sizes = Sizes {
        paper: PAPER,
        real: PAPER / f64::from(plan.scale),
    };
    for (i, fill) in fills.iter().enumerate() {
        let y = top + i as f32 * ROW;
        let (w, h) = (22.0, 13.0);
        let swatch = Path::rectangle(Point::new(left, y), Size::new(w, h));
        frame.fill(&swatch, tone(rgb(fill.color)));
        if plan.patterns.closest(fill.hatch, sizes) >= 2.5 {
            let (w, h) = (f64::from(w), f64::from(h));
            let outline = [p(0.0, 0.0), p(w, 0.0), p(w, h), p(0.0, h)];
            let at = |q: Point2| Point::new(left + q.x as f32, y + (h - q.y) as f32);
            let path = Path::new(|path| {
                for [a, b] in plan.patterns.lines(fill.hatch, &[&outline], sizes) {
                    path.move_to(at(a));
                    path.line_to(at(b));
                }
            });
            frame.stroke(&path, stroke(HATCH, 0.5));
        }
        frame.stroke(&swatch, stroke(FAINT, 0.8));
        write(frame, &fill.says, left + 30.0, y + 6.5, 12.0);
    }
}

/// A room's name, number and area, at the point it was placed.
fn draw_room(frame: &mut Frame, room: &RoomShape, view: Transform, color: Color, bare: bool) {
    let at = view.to_screen(room.position, frame.size());
    let (last, color) = match &room.space {
        RoomSpace::Enclosed(_) => (format!("{:.1} m²", room.area() / 1e6), color),
        RoomSpace::Open => ("not enclosed".into(), FAULT),
        RoomSpace::Taken => ("space already used".into(), FAULT),
    };
    let lines = [room.name.clone(), room.number.clone(), last];
    for (i, shown) in lines.into_iter().enumerate() {
        let at = Point::new(at.x, at.y + (i as f32 - 1.0) * 15.0);
        match bare {
            true => bare_label(frame, shown, at, color),
            false => label(frame, shown, at, color),
        }
    }
}

/// A box that can be ticked, on the screen.
pub fn draw_tick(frame: &mut Frame, at: Point, is_on: bool) {
    let corner = Point::new(at.x - 5.5, at.y - 5.5);
    let square = Path::rectangle(corner, Size::new(11.0, 11.0));
    frame.fill(&square, tone(SHEET));
    frame.stroke(&square, stroke(ACCENT, 1.2));
    if is_on {
        let tick = Path::new(|path| {
            path.move_to(Point::new(at.x - 3.0, at.y));
            path.line_to(Point::new(at.x - 0.5, at.y + 3.0));
            path.line_to(Point::new(at.x + 3.5, at.y - 3.0));
        });
        frame.stroke(&tick, stroke(ACCENT, 1.5));
    }
}

/// How large a millimetre of paper is on the screen, for the names of grids.
pub const PER_PAPER: f32 = 3.0;
/// What is added to which end of a grid it is when its name is held.
const NAMES: usize = 2;
/// What holding its first corner counts as, after its names.
const CORNERS: usize = 4;

/// The ends of a line on the screen, and which way it goes at each.
#[derive(Debug, Clone, Copy)]
struct Ends {
    at: [Point; 2],
    along: [iced::Vector; 2],
}

impl Ends {
    /// Of what starts with one line and ends with another, or the same.
    fn of(first: Line2, last: Line2, view: Transform, size: Size) -> Self {
        let way = |line: Line2, at: f64| {
            let (p, (x, y)) = (line.at(at), line.direction_at(at));
            let on = Point2::new(p.x + x * 1e3, p.y + y * 1e3);
            let [p, on] = [p, on].map(|p| view.to_screen(p, size));
            (on - p) * (1.0 / p.distance(on).max(1e-3))
        };
        Self {
            at: [first.start, last.end].map(|p| view.to_screen(p, size)),
            along: [way(first, 0.0), way(last, last.length())],
        }
    }
}

/// Turns distances out from an end of a grid, and to its left, into places on
/// the screen, given both ends there.
fn beyond(ends: Ends, end: usize) -> impl Fn([f64; 2]) -> Point {
    let along = ends.along[end];
    // On screen y runs down, so the left of the line is this way.
    let left = iced::Vector::new(along.y, -along.x);
    let (at, way) = (ends.at[end], [-PER_PAPER, PER_PAPER][end]);
    move |[out, aside]| at + along * (out as f32 * way) + left * (aside as f32 * PER_PAPER)
}

/// Where the names of a grid are.
#[derive(Debug, Clone, Copy)]
struct Names {
    /// At its start, and at its end.
    shown: [bool; 2],
    /// How far to its left, in millimetres on paper.
    aside: [f64; 2],
}

impl Default for Names {
    fn default() -> Self {
        Self {
            shown: [false, true],
            aside: [0.0; 2],
        }
    }
}

impl Names {
    fn of(line: &PlanLine) -> Self {
        Self {
            shown: line.bubbles,
            aside: line.elbows,
        }
    }

    /// The middle of the name at each end, whether it shows or not.
    fn centres(self, ends: Ends) -> [Point; 2] {
        [0, 1].map(|end| {
            // One that is not there has not been moved aside either.
            let aside = if self.shown[end] {
                self.aside[end]
            } else {
                0.0
            };
            beyond(ends, end)(GridName::new(aside).centre)
        })
    }

    fn elbow(self, ends: Ends, end: usize) -> Option<Path> {
        let corners = GridName::new(self.aside[end]).elbow?;
        let corners = corners.map(beyond(ends, end));
        Some(Path::new(|path| {
            path.move_to(corners[0]);
            corners[1..].iter().for_each(|p| path.line_to(*p));
        }))
    }
}

/// A line in a plan that stands for something, as it is drawn.
#[derive(Clone, Copy)]
struct NamedLine<'a> {
    category: Category,
    name: &'a str,
    line: Line2,
    path: &'a [Point2],
    more: &'a [Line2],
    names: Names,
    is_mark: bool,
}

impl<'a> NamedLine<'a> {
    fn of(line: &'a PlanLine) -> Self {
        Self {
            category: line.category,
            name: &line.name,
            line: line.line,
            path: &line.path,
            more: &line.more,
            names: Names::of(line),
            is_mark: line.is_mark,
        }
    }
}

/// How far the arrow of the mark of an elevation reaches from its middle, in
/// millimetres on paper. Its ring is half as far out.
const ELEVATION_MARK: f64 = 6.0;

/// The corners of that arrow, ahead of the middle and to the left of it. Its
/// sides run along the ring.
fn elevation_arrow() -> [[f64; 2]; 3] {
    let half = ELEVATION_MARK / 2.0;
    [
        [ELEVATION_MARK, 0.0],
        [half * 0.5, half * 0.866],
        [half * 0.5, -half * 0.866],
    ]
}

/// A grid with its name in a bubble, or a section with arrows the way it looks.
fn draw_model_line(frame: &mut Frame, line: &PlanLine, view: Transform, ink: Ink) {
    let path = path_of(line.line, view, frame.size());
    let pen = match line.dashed {
        true => ink.dashed(),
        false => ink.stroke(1.5),
    };
    frame.stroke(&path, pen);
}

fn draw_line(frame: &mut Frame, mark: NamedLine<'_>, view: Transform, ink: Ink) {
    let NamedLine {
        category,
        name,
        line,
        path,
        more,
        names,
        is_mark,
    } = mark;
    let color = ink.color();
    let size = frame.size();
    let (a, b) = (
        view.to_screen(line.start, size),
        view.to_screen(line.end, size),
    );
    let length = a.distance(b).max(1.0);
    let along = iced::Vector::new((b.x - a.x) / length, (b.y - a.y) / length);
    if category == Category::Grids {
        for part in [line].iter().chain(more) {
            frame.stroke(&path_of(*part, view, size), ink.dashed());
        }
        let ends = Ends::of(line, *more.last().unwrap_or(&line), view, size);
        let centres = names.centres(ends);
        for (end, bubble) in centres.into_iter().enumerate() {
            if !names.shown[end] {
                continue;
            }
            if let Some(elbow) = names.elbow(ends, end) {
                frame.stroke(&elbow, ink.stroke(1.2));
            }
            frame.stroke(&Path::circle(bubble, 12.0), ink.stroke(1.2));
            bare_label(frame, name.into(), bubble, color);
        }
        return;
    }
    if category == Category::ScopeBoxes {
        for part in [line].iter().chain(more) {
            frame.stroke(&path_of(*part, view, size), ink.dashed());
        }
        // Its name inside its top left corner.
        if let Some(top) = more.get(2) {
            let corner = view.to_screen(top.start, size);
            let half = (name.chars().count() as f32 * 6.6 + 8.0) / 2.0;
            label(
                frame,
                name.into(),
                corner + iced::Vector::new(half + 4.0, 12.0),
                color,
            );
        }
        return;
    }
    if category == Category::ReferencePlanes {
        frame.stroke(&Path::line(a, b), ink.dashed());
        if !name.is_empty() {
            label(frame, name.into(), b + along * 8.0, color);
        }
        return;
    }
    if category == Category::RoomSeparation {
        frame.stroke(&Path::line(a, b), ink.dashed());
        return;
    }
    if matches!(category, Category::PropertyLines | Category::PathsOfTravel) {
        let width = if category == Category::PropertyLines {
            2.5
        } else {
            2.0
        };
        let stroke = Stroke {
            width: ink.stroke(width).width,
            ..ink.dashed()
        };
        frame.stroke(&Path::line(a, b), stroke);
        return;
    }
    if category == Category::AreaBoundaries {
        frame.stroke(&Path::line(a, b), ink.stroke(2.0));
        return;
    }
    if category == Category::GroundAreas {
        frame.stroke(&Path::line(a, b), ink.stroke(1.0));
        return;
    }
    // On screen y runs down, so the left of the line is this way.
    let left = iced::Vector::new(along.y, -along.x);
    if is_mark {
        let one = length / ELEVATION_MARK as f32;
        let ring = Path::circle(a, length / 2.0);
        frame.fill(&ring, tone(SHEET));
        frame.stroke(&ring, ink.stroke(1.2));
        let arrow = elevation_arrow()
            .map(|[ahead, aside]| a + along * (ahead as f32 * one) + left * (aside as f32 * one));
        let arrow = Path::new(|path| {
            path.move_to(arrow[0]);
            arrow[1..].iter().for_each(|p| path.line_to(*p));
            path.close();
        });
        frame.fill(&arrow, tone(color));
        // Clear of the arrow, whichever way that points.
        let wide = name.chars().count() as f32 * 3.4 + 6.0;
        let out = along.x.abs() * wide + along.y.abs() * 10.0 + 2.0;
        label(frame, name.into(), b + along * out, color);
        return;
    }
    let corners: Vec<_> = path.iter().map(|p| view.to_screen(*p, size)).collect();
    let (a, b) = match corners[..] {
        [first, .., last] => (first, last),
        _ => (a, b),
    };
    if corners.is_empty() {
        frame.stroke(&Path::line(a, b), ink.dashed());
    } else {
        // Thicker where it turns, as a break in a long line is easily missed.
        for (i, side) in corners.windows(2).enumerate() {
            let mut pen = ink.dashed();
            if i % 2 == 1 {
                pen = ink.stroke(2.0);
            }
            frame.stroke(&Path::line(side[0], side[1]), pen);
        }
    }
    for end in [a, b] {
        let arrow = Path::new(|path| {
            path.move_to(end + along * 7.0);
            path.line_to(end + along * -7.0);
            path.line_to(end + left * 12.0);
            path.close();
        });
        frame.fill(&arrow, tone(color));
    }
    label(frame, name.into(), a + along * -14.0 + left * -12.0, color);
}

fn draw_line_tool(frame: &mut Frame, tool: &LineTool, view: Transform) {
    let size = frame.size();
    for part in tool.joined().unwrap_or_default() {
        frame.stroke(&path_of(*part, view, size), stroke(ACCENT, 1.5));
    }
    if let Some(line) = tool.preview() {
        let category = match tool.kind {
            LineKind::Grid => Category::Grids,
            LineKind::Plane | LineKind::Divider => Category::ReferencePlanes,
            LineKind::Separator => Category::RoomSeparation,
            LineKind::Section => Category::Sections,
        };
        draw_line(
            frame,
            NamedLine {
                category,
                name: "",
                line,
                path: &[],
                more: &[],
                names: Names::default(),
                is_mark: false,
            },
            view,
            ACCENT.into(),
        );
        let (a, b) = (
            view.to_screen(line.start, size),
            view.to_screen(line.end, size),
        );
        let length = tool.size();
        let length = length.unwrap_or_else(|| format!("{:.0} mm", line.length()));
        let middle = mid(a, b);
        label(frame, length, Point::new(middle.x, middle.y - 16.0), ACCENT);
    }
    if let Some(snap) = tool.snap() {
        draw_snap(frame, snap, view);
    }
}

/// How far ahead of the camera what it sees is drawn, in pixels.
const SIGHT: f32 = 34.0;

/// Where what the camera sees ends on the screen, to turn it by.
fn sight_end(trail: &Trail, view: Transform, size: Size) -> Point {
    let (eye, (dx, dy)) = (view.to_screen(trail.eye, size), trail.ahead);
    Point::new(eye.x + dx as f32 * SIGHT, eye.y - dy as f32 * SIGHT)
}

/// The way that a walkthrough goes, and where on it the camera is.
fn draw_trail(frame: &mut Frame, trail: &Trail, view: Transform, near: Option<Hold>) {
    let size = frame.size();
    let screen = |at: Point2| view.to_screen(at, size);
    let path = Path::new(|path| {
        path.move_to(screen(trail.path[0]));
        trail.path[1..]
            .iter()
            .for_each(|p| path.line_to(screen(*p)));
    });
    frame.stroke(&path, dashed(ACCENT));
    for (i, stop) in trail.stops.iter().enumerate() {
        let is_near = near == Some(Hold::Stop(i));
        let dot = Path::circle(screen(*stop), if is_near { 5.5 } else { 3.5 });
        frame.fill(&dot, tone(Color::WHITE));
        frame.stroke(&dot, stroke(ACCENT, 1.5));
    }
    // As wide as it sees, at the same size however far it is zoomed.
    let (eye, (dx, dy)) = (screen(trail.eye), trail.ahead);
    let (ahead, half) = ((dx as f32, -dy as f32), 0.55);
    let corner = |side: f32| {
        Point::new(
            eye.x + (ahead.0 - ahead.1 * side * half) * SIGHT,
            eye.y + (ahead.1 + ahead.0 * side * half) * SIGHT,
        )
    };
    let sight = Path::new(|path| {
        path.move_to(eye);
        path.line_to(corner(1.0));
        path.line_to(corner(-1.0));
        path.close();
    });
    frame.fill(&sight, tone(ACCENT.scale_alpha(0.25)));
    frame.stroke(&sight, stroke(ACCENT, 1.2));
    frame.fill(&Path::circle(eye, 4.0), tone(ACCENT));
    if let Some(i) = trail.at {
        let is_near = near == Some(Hold::Sight(i));
        let end = sight_end(trail, view, size);
        let dot = Path::circle(end, if is_near { 5.5 } else { 4.0 });
        frame.fill(&dot, tone(ACCENT));
        frame.stroke(&dot, stroke(Color::WHITE, 1.0));
    }
}

/// Floors show only their edges, so that what stands on them stays clear.
/// Something about to be placed, as the outlines of its parts.
fn draw_parts(frame: &mut Frame, shape: &ComponentShape, view: Transform) {
    let size = frame.size();
    for prism in &shape.prisms {
        let path = outline(&prism.outline, view, size);
        frame.fill(&path, tone(ACCENT.scale_alpha(0.12)));
        frame.stroke(&path, stroke(ACCENT, 1.2));
    }
    for line in &shape.symbol {
        frame.stroke(&path_of(*line, view, size), stroke(ACCENT, 1.2));
    }
}

/// Walls where they are cut, and seen from above, in views with colours.
const CUT_WALL: Color = Color::from_rgb(0.72, 0.66, 0.58);
const LOW_WALL: Color = Color::from_rgb(0.90, 0.87, 0.80);

/// The colour of a floor and so on, in views with colours.
fn slab_shade(category: Category) -> Option<Color> {
    Some(match category {
        Category::Floors => Color::from_rgb(0.91, 0.86, 0.76),
        Category::Roofs => Color::from_rgb(0.80, 0.62, 0.55),
        Category::Ceilings | Category::Soffits => Color::from_rgb(0.93, 0.94, 0.95),
        _ => return None,
    })
}

/// What fills things in a plan that are not seen through.
fn solid_fill(category: Category) -> Option<Color> {
    match category {
        Category::Columns | Category::StructuralColumns => Some(CUT_FILL),
        Category::Shafts | Category::Topography | Category::Mass => None,
        _ if category.is_slab() || category.is_run() => None,
        _ => Some(SHEET),
    }
}

/// Fills a floor and so on.
fn fill_slab(frame: &mut Frame, slab: &PlanSlab, view: Transform, color: Color) {
    let size = frame.size();
    let path = Path::new(|path| {
        for points in &slab.loops {
            let points: Vec<_> = points.iter().map(|p| view.to_screen(*p, size)).collect();
            add_outline(path, &points);
        }
    });
    // Holes are left out, whichever way round they run.
    let fill = canvas::Fill {
        rule: canvas::fill::Rule::EvenOdd,
        ..color.into()
    };
    frame.fill(&path, fill);
}

fn draw_slab(
    frame: &mut Frame,
    slab: &PlanSlab,
    view: Transform,
    (ink, linework): (&dyn Fn(Option<ElementId>) -> Ink, &Linework),
    fill: Option<Color>,
) {
    let size = frame.size();
    let is_slab = slab.category.is_slab();
    if is_slab && let Some(color) = fill {
        fill_slab(frame, slab, view, color);
    }
    for (i, points) in slab.loops.iter().enumerate() {
        let path = outline(points, view, size);
        if let Some(fill) = fill.filter(|_| !is_slab) {
            frame.fill(&path, fill);
        }
        let ink = ink(slab.part(i));
        match linework.is_on(slab.id) {
            true => linework.draw(frame, slab.id, &closed(points), view, ink.stroke(1.0)),
            false => frame.stroke(&path, ink.stroke(1.0)),
        }
    }
    for (i, ridge) in slab.ridges.iter().enumerate() {
        let ink = ink(slab.ridge_part(i));
        linework.draw(frame, slab.id, &ridge.points(), view, ink.stroke(1.0));
    }
}

pub fn add_line(path: &mut canvas::path::Builder, points: &[Point2], view: Transform, size: Size) {
    let mut points = points.iter().map(|q| view.to_screen(*q, size));
    if let Some(first) = points.next() {
        path.move_to(first);
        points.for_each(|q| path.line_to(q));
    }
}

/// A straight or curved line.
fn path_of(line: Line2, view: Transform, size: Size) -> Path {
    Path::new(|path| {
        let mut points = line.points().into_iter().map(|p| view.to_screen(p, size));
        if let Some(first) = points.next() {
            path.move_to(first);
            points.for_each(|p| path.line_to(p));
        }
    })
}

/// The building fades back, and the sketch is drawn over it.
pub fn draw_sketch(frame: &mut Frame, sketch: &Sketch, view: Transform) {
    let size = frame.size();
    let screen = |p| view.to_screen(p, size);
    frame.fill_rectangle(Point::ORIGIN, size, tone(SHEET.scale_alpha(0.6)));
    for (i, line) in sketch.lines().iter().enumerate() {
        let (a, b) = (screen(line.start), screen(line.end));
        let (color, width) = if sketch.is_fault(i) {
            (FAULT, 4.0)
        } else if sketch.is_selected(i) {
            (ACCENT, 4.0)
        } else {
            (SNAP, 2.0)
        };
        let line_dash = match sketch.look(i) {
            EdgeLine::Invisible => dashed(color).line_dash,
            _ => LineDash::default(),
        };
        let line = path_of(*line, view, size);
        frame.stroke(
            &line,
            Stroke {
                line_dash,
                ..stroke(color, width)
            },
        );
        if let Some(slope) = sketch.slope(i) {
            let shown = format!("◺ {:.0}°", slope.to_degrees());
            label(frame, shown, mid(a, b), color);
        }
    }
    for line in sketch.preview() {
        frame.stroke(&path_of(*line, view, size), stroke(ACCENT, 2.0));
    }
    if let Some(arrow) = sketch.arrow() {
        let (color, width) = match sketch.is_arrow_selected() {
            true => (ACCENT, 4.0),
            false => (SNAP, 2.0),
        };
        let (tail, head) = (screen(arrow.line.start), screen(arrow.line.end));
        let angle = (head.y - tail.y).atan2(head.x - tail.x);
        let barb = |turn: f32| {
            let (y, x) = (angle + turn).sin_cos();
            Point::new(head.x - x * 14.0, head.y - y * 14.0)
        };
        for (a, b) in [(tail, head), (barb(0.45), head), (barb(-0.45), head)] {
            frame.stroke(&Path::line(a, b), stroke(color, width));
        }
        // Beyond each end, so that they are clear of the arrow itself.
        let beyond = |p: Point, by: f32| Point::new(p.x + angle.cos() * by, p.y + angle.sin() * by);
        label(
            frame,
            format!("{:+.0}", arrow.tail),
            beyond(tail, -24.0),
            color,
        );
        label(
            frame,
            format!("{:+.0}", arrow.head),
            beyond(head, 24.0),
            color,
        );
    }
    if let (Some(line), Some(shown)) = (sketch.preview().first(), sketch.size()) {
        let middle = screen(line.at(line.length() / 2.0));
        label(frame, shown, Point::new(middle.x, middle.y - 14.0), ACCENT);
    }
    if let Some(snap) = sketch.snap() {
        draw_snap(frame, snap, view);
    }
}

fn rgb(c: paramaxis_core::Color) -> Color {
    Color::from_rgb8(c.r, c.g, c.b)
}

/// Where a line of an imported drawing goes, with any curves divided up.
fn placed_points(placed: &PlacedDrawing, path: &ImportedPath) -> Vec<Point2> {
    if path.bulges.is_empty() {
        return path.points.iter().map(|q| placed.place(*q)).collect();
    }
    let mut points = vec![];
    for line in path.lines() {
        points.pop();
        points.extend(placed.place_line(line).points());
    }
    points
}

/// Where the middle of some writing's height is at its left end, and its
/// angle. In a mirrored drawing it still reads forwards.
fn written(placed: &PlacedDrawing, text: &ImportedText) -> (Point2, f64) {
    let angle = match placed.mirrored {
        true => placed.rotation - text.angle,
        false => placed.rotation + text.angle,
    };
    let at = placed.place(text.at);
    let (sin, cos) = angle.sin_cos();
    let up = text.height / 2.0;
    (Point2::new(at.x - sin * up, at.y + cos * up), angle)
}

/// Draws an imported drawing in its own colours, or all in one.
/// Scanned points, as small squares no nearer together than those can be told
/// apart, so that the work is the same however many points there are.
fn draw_cloud(frame: &mut Frame, points: &[Point2], view: Transform, color: Color) {
    const DOT: f32 = 1.5;
    let size = frame.size();
    let columns = (size.width / DOT).ceil().max(0.0) as usize;
    let rows = (size.height / DOT).ceil().max(0.0) as usize;
    let mut dots = vec![false; columns * rows];
    for p in points {
        let at = view.to_screen(*p, size);
        if at.x >= 0.0 && at.y >= 0.0 {
            let (i, j) = ((at.x / DOT) as usize, (at.y / DOT) as usize);
            if i < columns && j < rows {
                dots[j * columns + i] = true;
            }
        }
    }
    let color = tone(color);
    for (j, row) in dots.chunks(columns.max(1)).enumerate() {
        let mut i = 0;
        while let Some(start) = row[i..].iter().position(|d| *d).map(|n| n + i) {
            let end = row[start..].iter().position(|d| !d);
            i = end.map_or(row.len(), |n| n + start);
            let corner = Point::new(start as f32 * DOT, j as f32 * DOT);
            frame.fill_rectangle(corner, Size::new((i - start) as f32 * DOT, DOT), color);
        }
    }
}

fn draw_imported(frame: &mut Frame, placed: &PlacedDrawing, view: Transform, own: Option<Ink>) {
    let size = frame.size();
    let own = own.unwrap_or_default();
    for fill in placed.fills() {
        let path = Path::new(|path| {
            for points in &fill.loops {
                let mut points = points
                    .iter()
                    .map(|q| view.to_screen(placed.place(*q), size));
                if let Some(first) = points.next() {
                    path.move_to(first);
                    points.for_each(|q| path.line_to(q));
                    path.close();
                }
            }
        });
        let fill = canvas::Fill {
            rule: canvas::fill::Rule::EvenOdd,
            ..tone(own.color.unwrap_or(rgb(fill.color))).into()
        };
        frame.fill(&path, fill);
    }
    let mut batches: Vec<(Color, f32, Vec<Vec<Point>>)> = vec![];
    for path in placed.paths() {
        let mut reaches = [false; 4];
        let points = placed_points(placed, path).into_iter();
        let points: Vec<_> = points.map(|q| view.to_screen(q, size)).collect();
        for q in &points {
            let sides = [
                q.x >= 0.0,
                q.x <= size.width,
                q.y >= 0.0,
                q.y <= size.height,
            ];
            for (reaches, side) in reaches.iter_mut().zip(sides) {
                *reaches |= side;
            }
        }
        if reaches.contains(&false) {
            continue;
        }
        let color = own.color.unwrap_or(rgb(path.color));
        // As wide beside the usual lines as it is on paper.
        let width = path.width.map_or(1.0, |w| (w as f32 * 4.0).max(0.5));
        let alike = |(c, w, _): &&mut (Color, f32, _)| *c == color && *w == width;
        match batches.iter_mut().find(alike) {
            Some((.., paths)) => paths.push(points),
            None => batches.push((color, width, vec![points])),
        }
    }
    for (color, width, paths) in batches {
        let path = Path::new(|path| {
            for points in &paths {
                path.move_to(points[0]);
                points[1..].iter().for_each(|q| path.line_to(*q));
            }
        });
        let ink = Ink {
            color: Some(color),
            ..own
        };
        frame.stroke(&path, ink.stroke(width));
    }
    for text in placed.texts() {
        let (at, angle) = written(placed, text);
        let height = (text.height / view.scale) as f32;
        let at = view.to_screen(at, size);
        let wide = height * text.text.chars().count() as f32;
        if at.x > -wide && at.x < size.width + wide && at.y > -wide && at.y < size.height + wide {
            let color = own.color.unwrap_or(rgb(text.color));
            write(frame, &text.text, at, -angle as f32, height, color, false);
        }
    }
}

/// Fills shapes with patterns, where those are not too small to be made out.
/// `scale` is how many millimetres each one on paper stands for.
pub fn draw_hatches(
    frame: &mut Frame,
    shapes: impl Iterator<Item = (Vec<Vec<Point2>>, Hatch)>,
    patterns: &Patterns,
    view: Transform,
    scale: f64,
) {
    let size = frame.size();
    let sizes = Sizes::model(scale);
    let path = Path::new(|path| {
        for (outlines, hatch) in shapes {
            if patterns.closest(hatch, sizes) / view.scale < 2.5 {
                continue;
            }
            let outlines = outlines.iter().filter(|o| has_room(o, scale));
            let outlines: Vec<_> = outlines.map(|o| &o[..]).collect();
            for [a, b] in patterns.lines(hatch, &outlines, sizes) {
                path.move_to(view.to_screen(a, size));
                path.line_to(view.to_screen(b, size));
            }
        }
    });
    frame.stroke(&path, stroke(HATCH, 0.5));
}

/// Draws the pattern on the face of a floor or a ceiling, unless it is too fine
/// to be made out.
fn draw_face(frame: &mut Frame, slab: &PlanSlab, laid: &Laid, plan: &Plan, view: Transform) {
    let (size, sizes) = (frame.size(), Sizes::model(f64::from(plan.scale)));
    if plan.patterns.closest(laid.hatch, sizes) / view.scale < 4.0 {
        return;
    }
    let loops: Vec<_> = slab.loops.iter().map(|l| &l[..]).collect();
    let path = Path::new(|path| {
        for [a, b] in plan.patterns.laid(laid, &loops, sizes) {
            path.move_to(view.to_screen(a, size));
            path.line_to(view.to_screen(b, size));
        }
    });
    frame.stroke(&path, stroke(HATCH, 0.5));
}

/// Draws walls seen from above, then cut ones over them. Outlines go under
/// the fills, so where walls overlap they read as one shape.
fn draw_walls(frame: &mut Frame, plan: &Plan, view: Transform) {
    let size = frame.size();
    // Walls drawn alike merge where they meet, so each colour goes separately.
    let mut inks: Vec<Option<Ink>> = vec![None];
    for ink in plan.walls.iter().filter_map(|w| plan.looks.get(&w.id)) {
        if !inks.contains(&Some(*ink)) {
            inks.push(Some(*ink));
        }
    }
    let walls = &plan.walls;
    let visible = |points: &[Point]| {
        let reaches = |v: fn(&Point) -> f32, limit: f32| {
            points.iter().any(|p| v(p) >= 0.0) && points.iter().any(|p| v(p) <= limit)
        };
        reaches(|p| p.x, size.width) && reaches(|p| p.y, size.height)
    };
    let styles = [
        (false, SHEET, FAINT, 2.0),
        // Half of each line is hidden by the fill.
        (true, CUT_FILL, INK, 3.0),
    ];
    let each = styles
        .iter()
        .flat_map(|style| inks.iter().map(move |own| (*style, *own)));
    for ((cut, fill, usual, width), own) in each {
        let ink = own.unwrap_or_default();
        let ink = Ink {
            color: ink.color.or(Some(usual)),
            ..if cut { ink.cutting() } else { ink }
        };
        let alike = |w: &&PlanWall| {
            !w.is_curtain && w.is_cut == cut && plan.looks.get(&w.id).copied() == own
        };
        let path = Path::new(|path| {
            for wall in walls.iter().filter(alike) {
                for outline in &wall.outlines {
                    let points: Vec<_> = outline.iter().map(|p| view.to_screen(*p, size)).collect();
                    if visible(&points) {
                        add_outline(path, &points);
                    }
                }
            }
        });
        let fill = plan.wall_fill(cut, fill);
        // With no fill, the whole width of the line is seen, as it is when the
        // fill goes under it to show where walls meet.
        let mut line = ink.stroke(width / 2.0);
        if fill.is_some() && !plan.joins_shown {
            line.width *= 2.0;
        }
        if plan.joins_shown
            && let Some(fill) = fill
        {
            frame.fill(&path, plan.shade(fill));
        }
        let restyled = |w: &&PlanWall| plan.linework.is_on(w.id);
        match walls.iter().filter(alike).any(|w| restyled(&w)) {
            false => frame.stroke(&path, line),
            true => {
                let usual = Path::new(|path| {
                    for wall in walls.iter().filter(alike) {
                        for outline in &wall.outlines {
                            for (own, run) in plan.linework.runs(wall.id, &closed(outline)) {
                                if own.is_none() {
                                    add_line(path, &run, view, size);
                                }
                            }
                        }
                    }
                });
                frame.stroke(&usual, line);
            }
        }
        if let Some(fill) = fill.filter(|_| !plan.joins_shown) {
            frame.fill(&path, plan.shade(fill));
        }
        for wall in walls.iter().filter(alike).filter(restyled) {
            for (own, run) in plan.own_edges(wall) {
                let path = Path::new(|path| add_line(path, &run, view, size));
                frame.stroke(&path, own.stroke(1.0));
            }
        }
    }
    let shown = |outlines: &[Vec<Point2>]| {
        let mut all = outlines.iter();
        all.any(|o| {
            visible(
                &o.iter()
                    .map(|p| view.to_screen(*p, size))
                    .collect::<Vec<_>>(),
            )
        })
    };
    let layers = plan.layer_shapes.iter();
    let layers: Vec<_> = layers.filter(|l| shown(&l.outlines)).collect();
    if plan.style.is_colored() {
        for layer in &layers {
            let path = Path::new(|path| {
                for outline in &layer.outlines {
                    let points = outline.iter().map(|p| view.to_screen(*p, size));
                    add_outline(path, &points.collect::<Vec<_>>());
                }
            });
            frame.fill(&path, cut_color(layer.coat, is_dark()));
        }
    }
    let hatched = layers.iter().map(|l| (l.outlines.clone(), l.coat.hatch));
    draw_hatches(frame, hatched, &plan.patterns, view, f64::from(plan.scale));
    for (id, line) in &plan.layers {
        let points = [line.start, line.end].map(|p| view.to_screen(p, size));
        if visible(&points) {
            let ink = plan.ink(*id, INK).stroke(0.7);
            plan.linework.draw(frame, *id, &line.points(), view, ink);
        }
    }
    for opening in walls.iter().flat_map(|w| &w.openings) {
        let points = opening.outline().map(|p| view.to_screen(p, size));
        if opening.is_cut && visible(&points) {
            let ink = plan.ink(opening.id, INK);
            if !plan.linework.is_on(opening.id) {
                draw_opening(frame, opening, view, &|part| {
                    plan.part_ink(opening.id, part, INK)
                });
                continue;
            }
            for points in opening_lines(opening) {
                (plan.linework).draw(frame, opening.id, &points, view, ink.stroke(1.0));
            }
        }
    }
}

/// A door as its open leaf and swing, or a window as its sill lines and glass.
fn draw_opening(
    frame: &mut Frame,
    opening: &PlanOpening,
    view: Transform,
    ink: &dyn Fn(OpeningPart) -> (Ink, bool),
) {
    let size = frame.size();
    let screen = |p| view.to_screen(p, size);
    let line = |a, b| Path::line(a, b);
    let [near, far] = opening.ends.map(|end| end.map(screen));
    let (leaf, swung) = (ink(OpeningPart::Leaf).0, ink(OpeningPart::Swing).0);
    for [hinge, tip, shut] in opening.swings() {
        let [hinge, tip, shut] = [hinge, tip, shut].map(screen);
        frame.stroke(&line(hinge, tip), leaf.stroke(2.5));
        let swing = Path::new(|path| {
            path.move_to(tip);
            // A quarter circle, as a curve close enough that the eye cannot tell.
            const K: f32 = 0.5523;
            let pull = |from: Point, to: Point| {
                Point::new(from.x + (to.x - hinge.x) * K, from.y + (to.y - hinge.y) * K)
            };
            path.bezier_curve_to(pull(tip, shut), pull(shut, tip), shut);
        });
        frame.stroke(&swing, swung.stroke(0.8));
    }
    // The edges, so that a door reads as one even when shut off from the room.
    let edge = match ink(OpeningPart::Frame) {
        (frame, own) if own || opening.category == Category::Windows => frame.stroke(1.0),
        _ => stroke(FAINT, 0.5),
    };
    frame.stroke(&line(near[0], far[0]), edge);
    frame.stroke(&line(near[1], far[1]), edge);
    let panes = opening.lines().into_iter();
    let panes = panes.filter(|(p, _)| matches!(p, OpeningPart::Glass | OpeningPart::Own(_)));
    for (part, pane) in panes {
        let thin = ink(part).0.stroke(1.0);
        let path = Path::new(|path| {
            for (i, point) in pane.into_iter().map(screen).enumerate() {
                match i {
                    0 => path.move_to(point),
                    _ => path.line_to(point),
                }
            }
        });
        frame.stroke(&path, thin);
    }
}

fn draw_opening_tool(frame: &mut Frame, tool: &OpeningTool, view: Transform) {
    let Some(shape) = tool.preview() else {
        return;
    };
    draw_new_opening(frame, shape, view);
    for (at, gap) in tool.clearances().into_iter().flatten() {
        let at = view.to_screen(at, frame.size());
        let at = Point::new(at.x, at.y - 22.0);
        label(frame, format!("{gap:.0}"), at, ACCENT);
    }
}

fn draw_hole_tool(frame: &mut Frame, tool: &HoleTool, view: Transform) {
    let Some(shape) = tool.preview() else {
        return;
    };
    draw_new_opening(frame, shape, view);
    if let Some(opening) = shape.openings().last() {
        let width = opening.to - opening.from;
        let middle = shape.geometry.location_line.at(opening.from + width / 2.0);
        let at = view.to_screen(middle, frame.size());
        let shown = match tool.typed() {
            "" => format!("{width:.0}"),
            typed => typed.into(),
        };
        label(frame, shown, Point::new(at.x, at.y - 22.0), ACCENT);
    }
}

/// The last opening in a wall, shown as about to be made.
fn draw_new_opening(frame: &mut Frame, shape: &WallShape, view: Transform) {
    let size = frame.size();
    let Some(opening) = shape.openings().last() else {
        return;
    };
    // Shown as cut whatever its height, since this is where it will go.
    let shown = PlanOpening {
        is_cut: true,
        ..PlanOpening::new(shape, opening, opening.bottom)
    };
    let body = outline(&shown.outline(), view, size);
    frame.fill(&body, tone(SHEET));
    frame.fill(&body, tone(ACCENT.scale_alpha(0.2)));
    draw_opening(frame, &shown, view, &|_| (ACCENT.into(), false));
}

fn draw_wall_tool(frame: &mut Frame, tool: &WallTool, view: Transform) {
    let size = frame.size();
    let screen = |p| view.to_screen(p, size);
    for wall in tool.preview() {
        let body = outline(&wall.outline(), view, size);
        frame.fill(&body, tone(ACCENT.scale_alpha(0.2)));
        frame.stroke(&body, stroke(FAINT, 1.0));
        // The exterior face is the heavier one, so it is clear which way Space turns it.
        let face = path_of(wall.exterior_face(), view, size);
        frame.stroke(&face, stroke(ACCENT, 2.5));
    }
    if let (Some(start), Some(target)) = (tool.start(), tool.target()) {
        let (a, b) = (screen(start), screen(target));
        frame.stroke(&Path::line(a, b), dashed(ACCENT));
        if tool.settings.shape == paramaxis_tools::Shape::Line {
            draw_dimension(frame, tool, Line2::new(start, target), a, b);
        } else {
            label(frame, tool.size().unwrap_or_default(), mid(a, b), ACCENT);
        }
    }
    if let Some(snap) = tool.snap() {
        draw_snap(frame, snap, view);
    }
}

pub fn dashed(color: Color) -> Stroke<'static> {
    Stroke {
        line_dash: LineDash {
            segments: &[5.0, 4.0],
            offset: 0,
        },
        ..stroke(color, 1.0)
    }
}

/// Solid when it takes only what is inside, dashed when it takes what it touches.
pub fn draw_box(frame: &mut Frame, start: Point, end: Point) {
    let corner = Point::new(start.x.min(end.x), start.y.min(end.y));
    let size = Size::new((end.x - start.x).abs(), (end.y - start.y).abs());
    let outline = Path::rectangle(corner, size);
    frame.fill(&outline, tone(ACCENT.scale_alpha(0.08)));
    if end.x < start.x {
        frame.stroke(&outline, dashed(ACCENT));
    } else {
        frame.stroke(&outline, stroke(ACCENT, 1.0));
    }
}

/// Draws what a tool would move or make, and what it snaps to.
pub fn draw_carried(frame: &mut Frame, tool: &ModifyTool, view: Transform) {
    let size = frame.size();
    let screen = |p| view.to_screen(p, size);
    let body = Path::new(|path| {
        for points in tool.preview_slabs().iter().flat_map(|s| &s.loops) {
            let points: Vec<_> = points.iter().map(|p| screen(*p)).collect();
            add_outline(path, &points);
        }
        for wall in tool.preview() {
            let points: Vec<_> = wall.outline().into_iter().map(screen).collect();
            add_outline(path, &points);
        }
    });
    frame.fill(&body, tone(ACCENT.scale_alpha(0.2)));
    frame.stroke(&body, stroke(ACCENT, 1.5));
    for line in tool.preview_lines() {
        frame.stroke(&path_of(*line, view, size), stroke(ACCENT, 1.5));
    }
    if let Some(snap) = tool.snap() {
        draw_snap(frame, snap, view);
    }
}

/// The same on an elevation, a section or a sheet, if that is where it is.
pub fn draw_modify_on(
    frame: &mut Frame,
    tool: &ModifyTool,
    side: Option<Side>,
    (doc, view, paper): (&Document, Transform, u32),
) {
    if side.is_none() || tool.side() != side {
        return;
    }
    for drawn in tool.drawn() {
        Mark::new(doc, drawn.clone()).draw(frame, view, paper, ACCENT);
    }
    draw_modify(frame, tool, view);
}

fn draw_modify(frame: &mut Frame, tool: &ModifyTool, view: Transform) {
    let size = frame.size();
    let screen = |p| view.to_screen(p, size);
    for guide in tool.guides() {
        frame.stroke(&path_of(*guide, view, size), dashed(SNAP));
    }
    draw_carried(frame, tool, view);
    if let Some(centre) = tool.centre() {
        frame.stroke(&Path::circle(screen(centre), 6.0), stroke(SNAP, 2.0));
    }
    if let Some((at, shown)) = tool.readout() {
        let at = screen(at);
        label(frame, shown.into(), Point::new(at.x, at.y - 22.0), ACCENT);
    }
}

fn mid(a: Point, b: Point) -> Point {
    Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0)
}

fn draw_dimension(frame: &mut Frame, tool: &WallTool, line: Line2, a: Point, b: Point) {
    let length = line.length();
    if length < 1.0 {
        return;
    }
    let shown = if tool.typed().is_empty() {
        let places = usize::from((length - length.round()).abs() > 0.05);
        format!("{length:.places$} mm")
    } else {
        format!("{}|", tool.typed())
    };
    // Set to one side of the wall so that neither hides the other.
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let reach = dx.hypot(dy).max(1.0);
    let middle = mid(a, b);
    let side = Point::new(middle.x + dy / reach * 34.0, middle.y - dx / reach * 22.0);
    label(frame, shown, side, ACCENT);
    let angle = (line.end.y - line.start.y).atan2(line.end.x - line.start.x);
    let angle = angle.to_degrees().rem_euclid(360.0);
    let beside = Point::new(a.x - dx / reach * 26.0, a.y - dy / reach * 18.0);
    label(frame, format!("{angle:.0}°"), beside, FAINT);
}

pub fn label(frame: &mut Frame, content: String, at: Point, color: Color) {
    let width = content.chars().count() as f32 * 6.6 + 8.0;
    let corner = Point::new(at.x - width / 2.0, at.y - 8.0);
    frame.fill_rectangle(
        corner,
        Size::new(width, 16.0),
        tone(SHEET.scale_alpha(0.85)),
    );
    bare_label(frame, content, at, color);
}

/// The same with nothing behind it.
fn bare_label(frame: &mut Frame, content: String, at: Point, color: Color) {
    frame.fill_text(Text {
        content,
        position: at,
        color: tone(color),
        size: 12.0.into(),
        font: notes::font(Lettering::default()),
        align_x: iced::widget::text::Alignment::Center,
        align_y: alignment::Vertical::Center,
        ..Text::default()
    });
}

fn draw_snap(frame: &mut Frame, snap: Snap, view: Transform) {
    let size = frame.size();
    let at = view.to_screen(snap.point, size);
    for guide in snap.guides.iter().flatten() {
        let from = view.to_screen(guide.start, size);
        frame.stroke(&Path::line(from, at), dashed(SNAP));
        // Where it is in line from.
        frame.fill(&Path::circle(from, 3.0), tone(SNAP));
    }
    let r = 6.0;
    let offset = |x: f32, y: f32| Point::new(at.x + x * r, at.y + y * r);
    let lines = |points: &[(f32, f32)]| {
        Path::new(|path| {
            for pair in points.chunks(2) {
                path.move_to(offset(pair[0].0, pair[0].1));
                path.line_to(offset(pair[1].0, pair[1].1));
            }
        })
    };
    let glyph = match snap.kind {
        // What it is in line with is drawn already, which says enough.
        SnapKind::Free | SnapKind::Angle | SnapKind::Aligned => {
            frame.fill(&Path::circle(at, 2.5), tone(ACCENT));
            return;
        }
        SnapKind::Endpoint => Path::rectangle(offset(-1.0, -1.0), Size::new(2.0 * r, 2.0 * r)),
        SnapKind::Centre => Path::circle(at, r),
        SnapKind::Midpoint => lines(&[
            (-1.0, 0.8),
            (1.0, 0.8),
            (1.0, 0.8),
            (0.0, -1.0),
            (0.0, -1.0),
            (-1.0, 0.8),
        ]),
        SnapKind::Intersection => lines(&[(-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (1.0, -1.0)]),
        SnapKind::Perpendicular => lines(&[
            (-1.0, -1.0),
            (-1.0, 1.0),
            (-1.0, 1.0),
            (1.0, 1.0),
            (-1.0, 0.0),
            (0.0, 0.0),
            (0.0, 0.0),
            (0.0, 1.0),
        ]),
        SnapKind::Scanned => lines(&[(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)]),
        SnapKind::Nearest => lines(&[
            (-1.0, -1.0),
            (1.0, -1.0),
            (1.0, -1.0),
            (-1.0, 1.0),
            (-1.0, 1.0),
            (1.0, 1.0),
            (1.0, 1.0),
            (-1.0, -1.0),
        ]),
    };
    frame.stroke(&glyph, stroke(SNAP, 2.0));
    let name = snap.kind.name().to_string();
    let beside = Point::new(at.x + 14.0 + name.len() as f32 * 3.3, at.y + 18.0);
    label(frame, name, beside, SNAP);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dark_canvas_turns_colours_over() {
        let light = |c: Color| 0.3 * c.r + 0.59 * c.g + 0.11 * c.b;
        assert!(light(turned_over(SHEET)) < 0.2 && light(turned_over(INK)) > 0.8);
        for color in [
            ACCENT, SNAP, BOUNDARY, PROPERTY, SEPARATOR, REFERENCE, SCOPE, TRAVEL, FAULT,
        ] {
            let shown = turned_over(color);
            // Still the same colour, and far enough from the background.
            let most = |c: Color| [c.r, c.g, c.b].iter().copied().fold(0.0, f32::max);
            let same = [(color.r, shown.r), (color.g, shown.g), (color.b, shown.b)];
            let top = same.iter().find(|(was, _)| *was == most(color)).unwrap();
            assert_eq!(top.1, most(shown), "{color:?}");
            assert!(light(shown) > 0.35, "{color:?} {}", light(shown));
        }
    }

    const SIZE: Size = Size::new(800.0, 600.0);

    #[test]
    fn screen_and_model_coordinates_agree() {
        let view = Transform {
            centre: Point2::new(500_000.0, -2000.0),
            scale: 12.5,
        };
        let p = view.to_model(Point::new(123.0, 456.0), SIZE);
        let back = view.to_screen(p, SIZE);
        assert!(back.distance(Point::new(123.0, 456.0)) < 0.01);
        // North is up.
        let higher = view.to_model(Point::new(123.0, 400.0), SIZE);
        assert!(higher.y > p.y);
    }

    #[test]
    fn zooming_holds_the_point_under_the_pointer() {
        let at = Point::new(700.0, 100.0);
        let before = Transform::fit(&[], SIZE);
        let after = before.zoomed(0.25, at, SIZE);
        let (p, q) = (before.to_model(at, SIZE), after.to_model(at, SIZE));
        assert!((p.x - q.x).abs() < 1e-6 && (p.y - q.y).abs() < 1e-6);
        assert_eq!(after.scale, before.scale / 4.0);
    }
}
