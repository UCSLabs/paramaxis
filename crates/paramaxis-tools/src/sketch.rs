//! Sketch mode: drawing the boundary of a floor, ceiling, roof or shaft, or
//! changing that of a region, or a detail or model line.

use std::collections::BTreeSet;

use paramaxis_core::{
    Boundary, BuiltIn, Category, Document, EdgeLine, ElementId, Error, Facing, Line2, Point2,
    RegionShape, Result, RoofProfile, Side, SlopeArrow, Surface, Through, TopConstraint, Value,
};

use crate::geometry::{fillet, keep, nearest_on, point, rounded, vec};
use crate::pen::run_of;
use crate::pick::{lines_on, picked_at};
use crate::plan::{PlanWall, guides, pick_wall};
use crate::shapes::{Drawn, Shape, spline, tangent_at};
use crate::snap::{Request, Snap, SnapOverride, snap};
use crate::wall_tool::{Pointer, parse_length};
use paramaxis_core::Plane;

/// How far apart two ends may be and still count as joined.
const JOINED: f64 = 1.0;
/// Picked lines that stop within this of a corner are run together.
const CORNER_REACH: f64 = 600.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SketchMode {
    Select,
    Draw(Shape),
    /// Takes the face of a wall on the side pointed at.
    PickWalls,
    /// Takes lines and edges that are there already.
    PickLines,
    Trim,
    /// Rounds the corner of two lines.
    Fillet,
    /// Draws the arrow that the whole thing slopes along.
    Arrow,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SketchSettings {
    pub type_id: ElementId,
    /// Height above the level.
    pub offset: f64,
    /// Angle in radians that new lines of a roof give it, or `None` for a gable.
    pub slope: Option<f64>,
    /// How far outside a picked wall the boundary goes.
    pub overhang: f64,
    /// How far up a shaft goes: to a level, or else by a height.
    pub to_level: Option<ElementId>,
    pub height: f64,
    /// What an opening goes through, if it is only one thing.
    pub through: Option<Through>,
    /// Number of sides of a polygon.
    pub sides: u32,
    /// Of the corners that Fillet makes, and of those drawn if they are rounded.
    pub radius: f64,
    /// Whether corners are rounded as they are drawn.
    pub rounds: bool,
}

impl SketchSettings {
    pub fn new(category: Category, type_id: ElementId) -> Self {
        let roof = category == Category::Roofs;
        Self {
            type_id,
            offset: if category == Category::Ceilings {
                2600.0
            } else {
                0.0
            },
            slope: roof.then_some(30f64.to_radians()),
            overhang: if roof { 300.0 } else { 0.0 },
            to_level: None,
            height: 6000.0,
            through: None,
            sides: 6,
            radius: 500.0,
            rounds: false,
        }
    }

    /// What is drawn on paper is smaller than what is built.
    fn suit(&mut self, side: Option<Side>) {
        if let Some(Side::Sheet(_)) = side {
            self.radius = 5.0;
        }
    }

    fn top(&self) -> TopConstraint {
        match self.to_level {
            Some(level) => TopConstraint::Level { level, offset: 0.0 },
            None => TopConstraint::Unconnected {
                height: self.height,
            },
        }
    }
}

/// What undo in a sketch goes back to.
type Moment = (Vec<SketchLine>, Option<SlopeArrow>);

#[derive(Debug, Clone, Copy, PartialEq)]
struct SketchLine {
    line: Line2,
    slope: Option<f64>,
    /// What an edge of a region is drawn in.
    look: EdgeLine,
    /// The wall it was picked from, which it is to follow.
    wall: Option<ElementId>,
}

#[derive(Debug)]
pub struct Sketch {
    pub category: Category,
    pub settings: SketchSettings,
    mode: SketchMode,
    level: Option<ElementId>,
    /// The elevation or section it is drawn on, if that is not a plan.
    side: Option<Side>,
    /// The element whose boundary this is, if it exists already.
    editing: Option<ElementId>,
    lines: Vec<SketchLine>,
    arrow: Option<SlopeArrow>,
    arrow_selected: bool,
    undo: Vec<Moment>,
    redo: Vec<Moment>,
    from: Option<Point2>,
    /// The second click of a shape that takes three.
    second: Option<Point2>,
    /// Those a spline has been given since the first.
    through: Vec<Point2>,
    picked: Option<(usize, Point2)>,
    /// Whether lines are picked with all that follow on from them.
    run: bool,
    selected: BTreeSet<usize>,
    /// Whether clicks add to what is selected, or take from it.
    pub adding: bool,
    /// Lines that stopped the sketch from being finished.
    faults: BTreeSet<usize>,
    snap: Option<Snap>,
    override_next: Option<SnapOverride>,
    typed: String,
    preview: Vec<Line2>,
    /// Which run of a stair it is of, if that is not its landings.
    stair_run: Option<usize>,
    /// Of a roof shaped from the side, which is kept as it is.
    profile: Option<RoofProfile>,
    /// What a model line is seen against, if it is not drawn as in a plan.
    against: Option<Plane>,
    /// Where it was last pointed at, if that was not in a plan.
    last: Option<Pointer>,
}

impl Sketch {
    pub fn new(category: Category, settings: SketchSettings) -> Self {
        Self {
            category,
            settings,
            mode: SketchMode::Draw(Shape::Line),
            level: None,
            side: None,
            editing: None,
            lines: vec![],
            arrow: None,
            arrow_selected: false,
            undo: vec![],
            redo: vec![],
            from: None,
            second: None,
            through: vec![],
            picked: None,
            run: false,
            selected: BTreeSet::new(),
            adding: false,
            faults: BTreeSet::new(),
            snap: None,
            override_next: None,
            typed: String::new(),
            preview: vec![],
            stair_run: None,
            profile: None,
            against: None,
            last: None,
        }
    }

    /// Where it was last pointed at on an elevation, a section or a sheet.
    pub fn last_pointed(&self) -> Option<Pointer> {
        self.last
    }

    /// Reopens the boundary of something already built.
    pub fn edit(doc: &Document, id: ElementId) -> Result<Self> {
        let category = doc.category(id)?;
        if category == Category::Walls {
            return Self::edit_wall(doc, id, None);
        }
        if let Ok(shape) = doc.region_shape(id) {
            return Self::edit_region(doc, id, shape);
        }
        if Self::is_run(category) {
            return Self::edit_run(doc, id);
        }
        if let Ok(landings) = doc.stair_landings(id) {
            return Self::edit_landings(doc, id, &landings);
        }
        let Boundary {
            loops,
            slopes,
            bulges,
            profile,
        } = doc.slab_boundary(id)?;
        let mut settings = SketchSettings::new(category, doc.type_of(id)?);
        if category == Category::Shafts {
            let number = |parameter| match doc.parameter(id, parameter).ok()?.value? {
                Value::Length(v) => Some(v),
                _ => None,
            };
            settings.offset = number(BuiltIn::BaseOffset).unwrap_or(0.0);
            settings.height = number(BuiltIn::UnconnectedHeight).unwrap_or(settings.height);
            if let TopConstraint::Level { level, .. } = doc.wall_top(id)? {
                settings.to_level = Some(level);
            }
            settings.through = doc.opening_through(id);
        } else {
            settings.offset = doc.slab_offset(id)?;
        }
        // Shafts follow nothing.
        let follows = doc.slab_walls(id).unwrap_or_default();
        let lines = loops.iter().enumerate().flat_map(|(i, l)| {
            let next = l.iter().cycle().skip(1);
            let slopes = slopes.get(i).cloned().unwrap_or(vec![None; l.len()]);
            let bulges = bulges.get(i).cloned().unwrap_or(vec![0.0; l.len()]);
            let walls = follows.get(i).cloned().unwrap_or(vec![None; l.len()]);
            let lines = l.iter().zip(next).zip(slopes).zip(bulges);
            lines
                .zip(walls)
                .map(|((((a, b), slope), bulge), wall)| SketchLine {
                    line: Line2::arc(*a, *b, bulge),
                    slope,
                    look: EdgeLine::Usual,
                    wall,
                })
                .collect::<Vec<_>>()
        });
        Ok(Self {
            mode: SketchMode::Select,
            level: Some(doc.slab_level(id)?),
            editing: Some(id),
            arrow: profile.as_ref().and_then(RoofProfile::arrow),
            profile: profile.filter(|p| p.arrow().is_none()),
            lines: lines.collect(),
            ..Self::new(category, settings)
        })
    }

    /// One run of a stair or a ramp, counted up from zero.
    pub fn edit_stair_run(doc: &Document, id: ElementId, run: usize) -> Result<Self> {
        let outline = doc.stair_run(id, run)?;
        Ok(Self {
            stair_run: Some(run),
            ..Self::edit_stair(doc, id, &outline)?
        })
    }

    /// All the landings of a stair together, as a closed outline for each.
    fn edit_landings(doc: &Document, id: ElementId, landings: &Boundary) -> Result<Self> {
        if landings.loops.is_empty() {
            return invalid("it has no landings");
        }
        Self::edit_stair(doc, id, landings)
    }

    fn edit_stair(doc: &Document, id: ElementId, landings: &Boundary) -> Result<Self> {
        let category = doc.category(id)?;
        let settings = SketchSettings::new(category, doc.type_of(id)?);
        let lines = landings.edges().into_iter().map(|line| SketchLine {
            line,
            slope: None,
            look: EdgeLine::Usual,
            wall: None,
        });
        Ok(Self {
            mode: SketchMode::Select,
            level: doc.level_of(id),
            editing: Some(id),
            lines: lines.collect(),
            ..Self::new(category, settings)
        })
    }

    /// The outline of a wall as seen from the side: in the view given if that
    /// looks squarely at it, or else in another that does.
    pub fn edit_wall(doc: &Document, id: ElementId, open: Option<(Side, Plane)>) -> Result<Self> {
        if !doc.can_shape_wall(id) {
            return invalid("only a wall that is straight and upright can have a profile");
        }
        let on = doc.wall_geometry(id)?.location_line;
        let open = open.filter(|(_, plane)| is_square(plane, on));
        let found = open.map_or_else(|| view_of(doc, on), Ok);
        let (side, plane) = found.map_err(|_| {
            let why = "draw a section that looks straight at the wall first, to edit it in";
            Error::InvalidValue(why.into())
        })?;
        let mut sketch = Self {
            mode: SketchMode::Select,
            editing: Some(id),
            side: Some(side),
            against: Some(plane),
            ..Self::new(
                Category::Walls,
                SketchSettings::new(Category::Walls, doc.type_of(id)?),
            )
        };
        let lines = doc.wall_profile(id)?.edges().into_iter();
        let lines = lines.map(|l| carried(l, |p| sketch.seen(doc, p)));
        let lines = lines.collect::<Result<Vec<_>>>()?;
        sketch.lines = lines.into_iter().map(|l| sketch.sloped(l)).collect();
        Ok(sketch)
    }

    /// Whether this is of the outline of a wall.
    pub fn is_of_wall(&self) -> bool {
        self.category == Category::Walls
    }

    fn finish_wall(&mut self, doc: &mut Document, id: ElementId) -> Result<ElementId> {
        let lines = self.lines().into_iter();
        let lines = lines.map(|l| carried(l, |p| self.placed(doc, p)));
        let lines = lines.collect::<Result<Vec<_>>>()?;
        let (loops, loose) = assemble(&lines);
        if !loose.is_empty() {
            self.faults = loose;
            return invalid("the marked lines do not form closed loops");
        }
        if loops.is_empty() {
            return invalid("no lines are left, so cancel and delete the wall instead");
        }
        let bend = |(p, i): &(Point2, usize)| match near(lines[*i].start, *p) {
            true => lines[*i].bulge,
            false => -lines[*i].bulge,
        };
        let outline = Boundary {
            bulges: match lines.iter().any(|l| l.is_arc()) {
                true => loops.iter().map(|l| l.iter().map(bend).collect()).collect(),
                false => vec![],
            },
            ..loops
                .iter()
                .map(|l| l.iter().map(|(p, _)| *p).collect())
                .collect::<Vec<Vec<_>>>()
                .into()
        };
        doc.transact("Edit Profile", |t| t.set_wall_profile(id, Some(outline)))?;
        Ok(id)
    }

    /// Which run of a stair or a ramp this is of, from zero, if it is of one.
    pub fn stair_run(&self) -> Option<usize> {
        self.stair_run
    }

    /// Whether this is of the landings of a stair or a ramp, or of one run.
    pub fn is_of_stair(&self) -> bool {
        matches!(self.category, Category::Stairs | Category::Ramps)
    }

    fn edit_region(doc: &Document, id: ElementId, shape: &RegionShape) -> Result<Self> {
        let level = drafted_level(doc, id)?;
        let mut settings = SketchSettings::new(Category::FilledRegions, doc.type_of(id)?);
        settings.suit(doc.drafted_side(id));
        let lines = shape.edges().into_iter().flatten();
        let lines = lines.map(|(line, look)| SketchLine {
            line,
            slope: None,
            look,
            wall: None,
        });
        Ok(Self {
            mode: SketchMode::Select,
            level,
            side: doc.drafted_side(id),
            editing: Some(id),
            lines: lines.collect(),
            ..Self::new(Category::FilledRegions, settings)
        })
    }

    /// Whether things of a category are kept as lines that follow each other.
    fn is_run(category: Category) -> bool {
        matches!(category, Category::DetailLines | Category::Lines)
    }

    /// Whether this is of a detail or model line, rather than a boundary.
    pub fn is_of_lines(&self) -> bool {
        Self::is_run(self.category)
    }

    /// Whether there are lines of something to sketch again.
    pub fn can_edit(doc: &Document, id: ElementId) -> bool {
        doc.slab_level(id).is_ok()
            || doc.can_shape_wall(id)
            || doc.region_shape(id).is_ok()
            || doc.model_line(id).is_ok()
            || doc.drawn_run(id).is_ok()
            || doc.stair_landings(id).is_ok_and(|l| !l.loops.is_empty())
    }

    fn edit_run(doc: &Document, id: ElementId) -> Result<Self> {
        let category = doc.category(id)?;
        let mut settings = SketchSettings::new(category, doc.type_of(id)?);
        settings.suit(doc.drafted_side(id));
        let mut sketch = Self {
            mode: SketchMode::Select,
            editing: Some(id),
            ..Self::new(category, settings)
        };
        let lines = match doc.model_line(id) {
            Ok(line) => {
                match doc.surface(&line.plane)? {
                    Surface::Flat(z) => sketch.level = level_under(doc, z),
                    Surface::Upright(on) => {
                        let (side, plane) = view_of(doc, on)?;
                        (sketch.side, sketch.against) = (Some(side), Some(plane));
                    }
                }
                let lines = line.lines().into_iter();
                let seen = |p| sketch.seen(doc, p);
                lines.map(|l| carried(l, seen)).collect::<Result<_>>()?
            }
            Err(_) => {
                sketch.level = drafted_level(doc, id)?;
                sketch.side = doc.drafted_side(id);
                doc.drawn_run(id)?
            }
        };
        sketch.lines = lines.into_iter().map(|l| sketch.sloped(l)).collect();
        Ok(sketch)
    }

    /// The plane of the model line or the wall being edited, as a line in plan,
    /// with the view it is seen in. None if it lies flat, or is a detail line.
    fn upright(&self, doc: &Document) -> Result<Option<(Plane, Line2)>> {
        let (Some(view), Some(id)) = (self.against, self.editing) else {
            return Ok(None);
        };
        if self.is_of_wall() {
            return Ok(Some((view, doc.wall_geometry(id)?.location_line)));
        }
        match doc.surface(&doc.model_line(id)?.plane)? {
            Surface::Upright(on) => Ok(Some((view, on))),
            Surface::Flat(_) => Ok(None),
        }
    }

    /// Where the view shows a place on the plane.
    fn seen(&self, doc: &Document, p: Point2) -> Result<Point2> {
        let Some((view, on)) = self.upright(doc)? else {
            return Ok(p);
        };
        let (at, z) = Surface::Upright(on).locate(p);
        Ok(Point2::new(view.across(at), z + self.foot(doc)?))
    }

    /// What heights are measured from: the base of a wall, or zero.
    fn foot(&self, doc: &Document) -> Result<f64> {
        match self.editing.filter(|_| self.is_of_wall()) {
            Some(id) => Ok(doc.wall_geometry(id)?.base_elevation),
            None => Ok(0.0),
        }
    }

    /// The place on the plane that the view shows somewhere.
    fn placed(&self, doc: &Document, p: Point2) -> Result<Point2> {
        let Some((view, on)) = self.upright(doc)? else {
            return Ok(p);
        };
        match view.meets(on, p.x) {
            Some(along) => Ok(Point2::new(along, p.y - self.foot(doc)?)),
            None => invalid("this view no longer sees the work plane"),
        }
    }

    /// Leaves a detail or model line as it is now. What has come apart from it
    /// becomes a line of its own.
    fn finish_run(&mut self, doc: &mut Document, id: ElementId) -> Result<ElementId> {
        let runs = follow(&self.lines()).map_err(|faults| {
            self.faults = faults;
            let why = "more than two of the marked lines meet, so it is not clear how they go on";
            Error::InvalidValue(why.into())
        })?;
        if runs.is_empty() {
            return invalid("no lines are left, so cancel and delete it instead");
        }
        let runs = runs.into_iter().map(|run| {
            let run = run.into_iter().map(|l| carried(l, |p| self.placed(doc, p)));
            Ok(run_of(&run.collect::<Result<Vec<_>>>()?))
        });
        let mut runs = runs.collect::<Result<Vec<_>>>()?.into_iter();
        doc.transact("Edit Line", |t| {
            if let Some((points, bulges)) = runs.next() {
                t.set_run(id, points, bulges)?;
            }
            runs.try_for_each(|(points, bulges)| t.add_run(id, points, bulges).map(drop))
        })?;
        Ok(id)
    }

    // ---- What to show ----

    pub fn prompt(&self) -> &'static str {
        match (self.mode, self.from.is_some() || self.picked.is_some()) {
            (SketchMode::Select, _) if self.is_of_lines() => {
                "Click a line to select it, with Ctrl or Cmd for more. Draw more, or Finish."
            }
            (SketchMode::Select, _) if self.is_of_wall() => {
                "Change the outline of the wall. It has to go from one end to the other. Then Finish."
            }
            (SketchMode::Select, _) if self.stair_run.is_some() => {
                "Change its sides. It has to go straight across at its foot and its head. Then Finish."
            }
            (SketchMode::Select, _) if self.is_of_stair() => {
                "Change the outline of each landing. It has to reach the runs on both sides. Then Finish."
            }
            (SketchMode::Select, _) => {
                "Click a line to select it, with Ctrl or Cmd for more. Finish when the boundary is closed."
            }
            (SketchMode::Draw(shape), _) => {
                let clicks = [self.from.is_some(), self.second.is_some()];
                let clicks = clicks.into_iter().filter(|c| *c).count();
                shape.prompt(clicks + self.through.len())
            }
            (SketchMode::Arrow, false) => "Click where the slope arrow starts.",
            (SketchMode::Arrow, true) => "Click where the slope arrow ends, or type its length.",
            (SketchMode::PickWalls, _) => "Point to one side of a wall and click.",
            (SketchMode::PickLines, _) => {
                "Click a line or an edge to draw along it. Tab takes all that follow on from it."
            }
            (SketchMode::Trim | SketchMode::Fillet, false) => {
                "Click the part of the first line to keep."
            }
            (SketchMode::Trim | SketchMode::Fillet, true) => {
                "Click the part of the second line to keep."
            }
        }
    }

    pub fn mode(&self) -> SketchMode {
        self.mode
    }

    pub fn lines(&self) -> Vec<Line2> {
        self.lines.iter().map(|l| l.line).collect()
    }

    /// Angle of the roof up from a line, in radians.
    pub fn slope(&self, line: usize) -> Option<f64> {
        self.lines[line].slope
    }

    /// What an edge of a region is drawn in.
    pub fn look(&self, line: usize) -> EdgeLine {
        self.lines[line].look
    }

    /// That of the selected line, if there is one.
    pub fn current_look(&self) -> Option<EdgeLine> {
        self.selected.first().map(|i| self.lines[*i].look)
    }

    pub fn set_look(&mut self, look: EdgeLine) {
        if self.selected.is_empty() {
            return;
        }
        self.record();
        for i in &self.selected {
            self.lines[*i].look = look;
        }
    }

    /// The slope that [`Self::set_slope`] would change: that of the selected
    /// line, or of new ones.
    pub fn current_slope(&self) -> Option<f64> {
        let selected = self.selected.first().map(|i| self.lines[*i].slope);
        selected.unwrap_or(self.settings.slope)
    }

    /// Sets the slope of the selected lines, or if there are none then of new ones.
    pub fn set_slope(&mut self, slope: Option<f64>) {
        if self.selected.is_empty() {
            self.settings.slope = slope;
            return;
        }
        self.record();
        for i in &self.selected {
            self.lines[*i].slope = slope;
        }
    }

    fn sloped(&self, line: Line2) -> SketchLine {
        let slope = self.settings.slope;
        SketchLine {
            line,
            slope: slope.filter(|_| self.category == Category::Roofs && self.arrow.is_none()),
            look: EdgeLine::Usual,
            wall: None,
        }
    }

    /// The arrow that the whole thing slopes along, instead of by its edges.
    pub fn arrow(&self) -> Option<SlopeArrow> {
        self.arrow
    }

    pub fn is_arrow_selected(&self) -> bool {
        self.arrow_selected
    }

    /// Whether what is sketched can slope along an arrow.
    pub fn takes_arrow(&self) -> bool {
        self.category.is_slab() && self.profile.is_none()
    }

    /// Changes how the arrow rises. Nothing happens if there is none.
    pub fn set_arrow_rise(&mut self, tail: f64, head: f64) {
        if let Some(arrow) = &mut self.arrow {
            (arrow.tail, arrow.head) = (tail, head);
        }
    }

    pub fn remove_arrow(&mut self) {
        if self.arrow.is_some() {
            self.record();
            self.arrow = None;
            self.arrow_selected = false;
        }
    }

    /// The shape being drawn, if one is.
    fn shape(&self) -> Option<Shape> {
        match self.mode {
            SketchMode::Draw(shape) => Some(shape),
            SketchMode::Arrow => Some(Shape::Line),
            _ => None,
        }
    }

    pub fn selected_count(&self) -> usize {
        self.selected.len()
    }

    pub fn is_selected(&self, line: usize) -> bool {
        self.selected.contains(&line)
    }

    pub fn is_fault(&self, line: usize) -> bool {
        self.faults.contains(&line)
    }

    pub fn preview(&self) -> &[Line2] {
        &self.preview
    }

    pub fn snap(&self) -> Option<Snap> {
        self.snap
    }

    pub fn typed(&self) -> &str {
        &self.typed
    }

    pub fn level(&self) -> Option<ElementId> {
        self.level
    }

    pub fn side(&self) -> Option<Side> {
        self.side
    }

    pub fn editing(&self) -> Option<ElementId> {
        self.editing
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    // ---- Input ----

    pub fn set_mode(&mut self, mode: SketchMode) {
        self.stop();
        self.mode = mode;
        self.selected.clear();
        self.arrow_selected = false;
    }

    pub fn override_snap(&mut self, mode: SnapOverride) {
        self.override_next = Some(mode);
    }

    /// Forgets what is half drawn.
    fn stop(&mut self) {
        self.from = None;
        self.second = None;
        self.through.clear();
        self.picked = None;
        self.snap = None;
        self.override_next = None;
        self.typed.clear();
        self.preview.clear();
    }

    /// Steps back, but never out of the sketch, which only finishing or
    /// cancelling leaves.
    pub fn escape(&mut self) {
        let busy = self.from.is_some() || self.picked.is_some();
        self.stop();
        if !busy {
            self.mode = SketchMode::Select;
            self.selected.clear();
            self.arrow_selected = false;
        }
    }

    /// Picks a whole run of lines rather than one, or goes back to one. Returns
    /// false if there is nothing to pick.
    pub fn switch_run(&mut self) -> bool {
        let picks = self.mode == SketchMode::PickLines && !self.preview.is_empty();
        self.run ^= picks;
        picks
    }

    pub fn pointer(
        &mut self,
        doc: &Document,
        level: ElementId,
        walls: &[PlanWall],
        pointer: Pointer,
    ) {
        if self.side.is_some() {
            return;
        }
        if self.level.is_some_and(|l| l != level) {
            self.preview.clear();
            self.snap = None;
            return;
        }
        let mut lines = guides(doc, Some(level), pointer);
        // Those drawn on the same plan, but not as this was before.
        let plan = self.editing.and_then(|id| doc.drafted_plan(id));
        let drawn = plan.map(|view| doc.detail_lines_on(view));
        let drawn = drawn.into_iter().flatten();
        lines.extend(drawn.filter(|d| Some(d.0) != self.editing).map(|d| d.1));
        if self.mode == SketchMode::PickLines {
            self.snap = None;
            let found = lines_on(doc, (plan, level), walls, pointer, self.editing);
            self.preview = picked_at(&found, pointer, 0.0, &mut self.run);
            return;
        }
        self.follow(walls, (&[], &lines), pointer);
    }

    /// The same on an elevation or a section, with what there is to snap to.
    pub fn side_pointer(&mut self, to: (&[Point2], &[Line2]), pointer: Pointer) {
        self.last = Some(pointer);
        self.follow(&[], to, pointer);
    }

    fn follow(
        &mut self,
        walls: &[PlanWall],
        (points, guides): (&[Point2], &[Line2]),
        pointer: Pointer,
    ) {
        self.preview.clear();
        self.snap = None;
        match self.mode {
            SketchMode::Draw(_) | SketchMode::Arrow => {
                let shape = self.shape().unwrap_or(Shape::Line);
                let line = shape != Shape::Rectangle;
                let across = matches!(shape, Shape::EndsArc | Shape::Ellipse | Shape::HalfEllipse);
                let bending = across && self.second.is_some();
                let guides = guides.iter().copied();
                // Back where a spline started closes it.
                let start = self.from.filter(|_| self.through.len() > 1);
                let points: Vec<_> = points.iter().copied().chain(start).collect();
                let lines: Vec<_> = self.lines().into_iter().chain(guides).collect();
                let found = snap(
                    walls,
                    &Request {
                        at: pointer.at,
                        from: self
                            .through
                            .last()
                            .copied()
                            .or(self.from)
                            .filter(|_| !bending),
                        tolerance: pointer.reach,
                        orthogonal: pointer.orthogonal && line,
                        rectangle: !line,
                        mode: self.override_next,
                        points: &points,
                        lines: &lines,
                    },
                );
                self.snap = Some(found);
                let lines = self.drawn().map_or(vec![], |d| d.lines());
                self.preview = match self.settings.rounds && self.mode != SketchMode::Arrow {
                    true => {
                        let all = self.with(&lines).into_iter().map(|l| l.line);
                        let new = |line: &Line2| !self.lines.iter().any(|l| l.line == *line);
                        all.filter(new).collect()
                    }
                    false => lines,
                };
            }
            SketchMode::PickWalls => {
                self.preview
                    .extend(face_under(walls, pointer, self.settings.overhang).map(|(l, _)| l));
            }
            SketchMode::Trim => {
                if let Some(lines) = self.trimmed(pointer) {
                    self.preview.extend(lines.map(|(_, line)| line));
                }
            }
            SketchMode::Fillet => {
                if let Some((lines, arc)) = self.rounded(pointer) {
                    self.preview.extend(lines.map(|(_, line)| line));
                    self.preview.push(arc);
                }
            }
            // From a plan, they have been found already.
            SketchMode::PickLines => {
                let found = guides.iter().map(|l| (0, *l)).collect();
                self.preview = picked_at(&found, pointer, 0.0, &mut self.run);
            }
            SketchMode::Select => {}
        }
    }

    /// What is being drawn, with the pointer as its last point.
    fn drawn(&self) -> Option<Drawn> {
        let (Some(shape), Some(from)) = (self.shape(), self.from) else {
            return None;
        };
        let lines = self.lines.iter();
        Some(Drawn {
            shape,
            from,
            second: self.second,
            through: self.through.clone(),
            to: self.snap?.point,
            sides: self.settings.sides,
            typed: parse_length(&self.typed),
            tangent: lines.rev().find_map(|l| tangent_at(l.line, from)),
        })
    }

    /// The size of what is being drawn, or what has been typed for it.
    pub fn size(&self) -> Option<String> {
        if !self.typed.is_empty() {
            return Some(format!("{}|", self.typed));
        }
        Some(self.drawn()?.size())
    }

    pub fn click(
        &mut self,
        doc: &Document,
        level: ElementId,
        walls: &[PlanWall],
        pointer: Pointer,
    ) -> Result<()> {
        if self.side.is_some() {
            return invalid("this sketch belongs to an elevation or a section");
        }
        if self.level.is_some_and(|l| l != level) {
            return invalid("this sketch belongs to another floor plan");
        }
        self.level = Some(level);
        self.pointer(doc, level, walls, pointer);
        self.clicked(walls, pointer)
    }

    pub fn side_click(&mut self, to: (&[Point2], &[Line2]), pointer: Pointer) -> Result<()> {
        self.side_pointer(to, pointer);
        self.clicked(&[], pointer)
    }

    fn clicked(&mut self, walls: &[PlanWall], pointer: Pointer) -> Result<()> {
        self.override_next = None;
        match self.mode {
            SketchMode::Draw(_) | SketchMode::Arrow if self.from.is_none() => {
                self.from = self.snap.map(|s| s.point);
            }
            SketchMode::Draw(_) | SketchMode::Arrow => self.place(),
            SketchMode::PickWalls => {
                if let Some((line, wall)) = face_under(walls, pointer, self.settings.overhang) {
                    self.record();
                    self.add_picked(line, Some(wall));
                }
            }
            SketchMode::PickLines => {
                let found = std::mem::take(&mut self.preview);
                self.run = false;
                if !found.is_empty() {
                    self.record();
                }
                match found[..] {
                    [line] if !self.is_of_lines() => self.add_picked(line, None),
                    // Those of a run meet each other already.
                    _ => {
                        let found = found.into_iter().map(|l| self.sloped(l));
                        let found: Vec<_> = found.collect();
                        self.lines.extend(found);
                    }
                }
            }
            SketchMode::Trim | SketchMode::Fillet => self.trim(pointer)?,
            SketchMode::Select => {
                let under = self.line_under(pointer);
                let arrow = self.arrow.filter(|_| under.is_none() && !self.adding);
                let gap = arrow.map(|a| nearest_on(a.line, vec(pointer.at)));
                let gap = gap.map(|p| p.distance(vec(pointer.at)));
                self.arrow_selected = gap.is_some_and(|gap| gap <= pointer.reach);
                match under.filter(|_| self.adding) {
                    Some(line) if !self.selected.remove(&line) => {
                        self.selected.insert(line);
                    }
                    Some(_) => {}
                    // A miss while adding is most likely a slip.
                    None if self.adding => {}
                    None => self.selected = under.into_iter().collect(),
                }
            }
        }
        self.preview.clear();
        Ok(())
    }

    /// Adds what is being drawn.
    fn place(&mut self) {
        let Some(drawn) = self.drawn() else {
            return;
        };
        if drawn.shape == Shape::Spline {
            let last = self.through.last().copied().unwrap_or(drawn.from);
            if near(last, drawn.to) {
                return;
            }
            self.through.push(drawn.to);
            if self.through.len() > 2 && near(drawn.from, drawn.to) {
                self.end_spline();
            }
            return;
        }
        let lines = drawn.lines();
        if lines.iter().any(|l| l.length() < JOINED) {
            return;
        }
        if !drawn.is_last() {
            self.second = Some(drawn.target());
            self.typed.clear();
            return;
        }
        if self.mode == SketchMode::Arrow {
            self.record();
            self.point_arrow(lines[0]);
            return;
        }
        let end = lines[0].end;
        // A line back to where others meet has closed the boundary.
        let closes = !drawn.shape.chains()
            || (self.lines.iter())
                .flat_map(|l| [l.line.start, l.line.end])
                .any(|p| near(p, end));
        self.record();
        self.lines = self.with(&lines);
        self.stop();
        self.from = (!closes).then_some(end);
    }

    /// Slopes everything along a line, which takes over from any edges that do.
    fn point_arrow(&mut self, line: Line2) {
        self.lines.iter_mut().for_each(|l| l.slope = None);
        let arrow = SlopeArrow {
            line,
            tail: self.arrow.map_or(0.0, |a| a.tail),
            head: 0.0,
        };
        // One that is drawn again keeps its angle.
        let usual = match self.category {
            Category::Roofs => 10f64.to_radians(),
            _ => (1.0f64 / 40.0).atan(),
        };
        let mut arrow = arrow.at_angle(self.arrow.map_or(usual, |a| a.angle()));
        arrow.head = arrow.head.round();
        self.arrow = Some(arrow);
        self.stop();
        self.mode = SketchMode::Select;
        self.selected.clear();
        self.arrow_selected = true;
    }

    /// The sketch with more lines, their corners rounded if they are to be.
    fn with(&self, more: &[Line2]) -> Vec<SketchLine> {
        let mut all = self.lines.clone();
        let first = all.len();
        all.extend(more.iter().map(|l| self.sloped(*l)));
        if !self.settings.rounds {
            return all;
        }
        for new in first..first + more.len() {
            for end in [0, 1] {
                let ends = |l: Line2| [l.start, l.end];
                let at = ends(all[new].line)[end];
                let others = (0..all.len()).filter(|i| *i != new);
                let meeting: Vec<_> = others
                    .filter_map(|i| {
                        let met = ends(all[i].line).into_iter().position(|p| near(p, at));
                        met.map(|end| (i, end))
                    })
                    .collect();
                // Where more meet there is no one corner.
                let [(other, met)] = meeting[..] else {
                    continue;
                };
                // Both as if they ran through the corner, to be put back after.
                let turned = |l: Line2, back: bool| if back { l.reversed() } else { l };
                let into = turned(all[new].line, end == 0);
                let out = turned(all[other].line, met == 1);
                if let Some(([a, b], arc)) = rounded(into, out, self.settings.radius) {
                    all[new].line = turned(a, end == 0);
                    all[other].line = turned(b, met == 1);
                    let like = all[new];
                    all.push(SketchLine {
                        line: arc,
                        slope: None,
                        ..like
                    });
                }
            }
        }
        all
    }

    /// Adds a spline through what has been clicked.
    fn end_spline(&mut self) {
        let Some(from) = self.from.filter(|_| !self.through.is_empty()) else {
            return;
        };
        let lines = spline(&[&[from], &self.through[..]].concat());
        self.record();
        let drawn: Vec<_> = lines.into_iter().map(|l| self.sloped(l)).collect();
        self.lines.extend(drawn);
        self.stop();
    }

    /// Enter: draws a line of the typed length, or ends a spline.
    pub fn enter(&mut self) -> Result<()> {
        if self.typed.is_empty() {
            self.end_spline();
            return Ok(());
        }
        if parse_length(&self.typed).is_none() {
            let typed = std::mem::take(&mut self.typed);
            return invalid(format!("{typed:?} is not a length"));
        }
        self.place();
        Ok(())
    }

    pub fn type_char(&mut self, c: char) -> bool {
        let drawing = self.drawn().is_some_and(|d| d.shape.is_typed());
        let unit = c == 'm' && !self.typed.is_empty();
        let used = drawing && (c.is_ascii_digit() || c == '.' || unit);
        if used {
            self.typed.push(c);
            self.show_drawn();
        }
        used
    }

    pub fn backspace(&mut self) {
        self.typed.pop();
        self.show_drawn();
    }

    fn show_drawn(&mut self) {
        if let Some(drawn) = self.drawn() {
            self.preview = drawn.lines();
        }
    }

    pub fn delete_selected(&mut self) {
        if self.arrow_selected {
            self.remove_arrow();
            return;
        }
        if self.selected.is_empty() {
            return;
        }
        self.record();
        let gone = std::mem::take(&mut self.selected);
        let mut i = 0;
        self.lines.retain(|_| {
            i += 1;
            !gone.contains(&(i - 1))
        });
    }

    // ---- The sketch's own history ----

    /// Remembers the lines as they are, before a change.
    fn record(&mut self) {
        self.undo.push((self.lines.clone(), self.arrow));
        self.redo.clear();
        self.faults.clear();
    }

    pub fn undo(&mut self) {
        if let Some((lines, arrow)) = self.undo.pop() {
            let now = std::mem::replace(&mut self.lines, lines);
            self.redo
                .push((now, std::mem::replace(&mut self.arrow, arrow)));
            self.moved_in_history();
        }
    }

    pub fn redo(&mut self) {
        if let Some((lines, arrow)) = self.redo.pop() {
            let now = std::mem::replace(&mut self.lines, lines);
            self.undo
                .push((now, std::mem::replace(&mut self.arrow, arrow)));
            self.moved_in_history();
        }
    }

    fn moved_in_history(&mut self) {
        self.stop();
        self.selected.clear();
        self.arrow_selected = false;
        self.faults.clear();
    }

    // ---- Picking and trimming ----

    /// Adds a wall's face, running it and its neighbours together at corners.
    fn add_picked(&mut self, mut new: Line2, wall: Option<ElementId>) {
        for SketchLine { line, .. } in &mut self.lines {
            let ends = [(line.start, true), (line.end, false)];
            let pairs = ends
                .into_iter()
                .flat_map(|a| [(a, (new.start, true)), (a, (new.end, false))]);
            let nearest = pairs.min_by(|a, b| {
                let gap =
                    |((p, _), (q, _)): &((Point2, bool), (Point2, bool))| vec(*p).distance(vec(*q));
                gap(a).total_cmp(&gap(b))
            });
            let Some(((p, p_start), (q, q_start))) = nearest else {
                continue;
            };
            let Some(corner) = line.crossing(new, p).map(vec) else {
                continue;
            };
            if corner.distance(vec(p)) > CORNER_REACH || corner.distance(vec(q)) > CORNER_REACH {
                continue;
            }
            let corner = point(corner);
            *line = line.with_end(usize::from(!p_start), corner);
            new = new.with_end(usize::from(!q_start), corner);
        }
        self.lines.push(SketchLine {
            wall,
            ..self.sloped(new)
        });
    }

    fn line_under(&self, pointer: Pointer) -> Option<usize> {
        let gap = |l: &SketchLine| nearest_on(l.line, vec(pointer.at)).distance(vec(pointer.at));
        let lines = self.lines.iter().map(gap).enumerate();
        lines
            .filter(|(_, gap)| *gap <= pointer.reach)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    /// Both lines as trimming would leave them, once the first is picked.
    fn trimmed(&self, pointer: Pointer) -> Option<[(usize, Line2); 2]> {
        let (first, first_at) = self.picked?;
        let second = self.line_under(pointer).filter(|i| *i != first)?;
        let (a, b) = (self.lines[first].line, self.lines[second].line);
        let meet = vec(a.crossing(b, pointer.at)?);
        Some([
            (first, keep(a, first_at, meet)),
            (second, keep(b, pointer.at, meet)),
        ])
    }

    /// The same with an arc between them.
    fn rounded(&self, pointer: Pointer) -> Option<([(usize, Line2); 2], Line2)> {
        let (first, first_at) = self.picked?;
        let second = self.line_under(pointer).filter(|i| *i != first)?;
        let (a, b) = (self.lines[first].line, self.lines[second].line);
        let meet = vec(a.crossing(b, pointer.at)?);
        let kept = [(a, first_at), (b, pointer.at)];
        let ([a, b], arc) = fillet(kept, meet, self.settings.radius)?;
        Some(([(first, a), (second, b)], arc))
    }

    fn trim(&mut self, pointer: Pointer) -> Result<()> {
        let Some(under) = self.line_under(pointer) else {
            return Ok(());
        };
        if self.picked.is_none() {
            self.picked = Some((under, pointer.at));
            return Ok(());
        }
        let (lines, arc) = if self.mode == SketchMode::Fillet {
            let Some((lines, arc)) = self.rounded(pointer) else {
                return invalid("those lines have no straight corner with room for that radius");
            };
            (lines, Some(arc))
        } else {
            let Some(lines) = self.trimmed(pointer) else {
                return invalid("those lines have no corner to meet at");
            };
            (lines, None)
        };
        self.record();
        if let Some(line) = arc {
            let like = self.lines[lines[0].0];
            self.lines.push(SketchLine {
                line,
                slope: None,
                wall: None,
                ..like
            });
        }
        for (i, line) in lines {
            self.lines[i].line = line;
        }
        self.picked = None;
        Ok(())
    }

    // ---- Finishing ----

    /// Builds the element, or says what is wrong and marks the lines at fault.
    pub fn finish(&mut self, doc: &mut Document) -> Result<ElementId> {
        self.end_spline();
        self.stop();
        self.faults.clear();
        if let Some(id) = self.editing.filter(|_| self.is_of_lines()) {
            return self.finish_run(doc, id);
        }
        if let Some(id) = self.editing.filter(|_| self.is_of_wall()) {
            return self.finish_wall(doc, id);
        }
        let (loops, loose) = assemble(&self.lines());
        if !loose.is_empty() {
            self.faults = loose;
            return invalid("the marked lines do not form closed loops");
        }
        let SketchSettings {
            type_id, offset, ..
        } = self.settings;
        let points = loops.iter().map(|l| l.iter().map(|(p, _)| *p).collect());
        let slopes = loops
            .iter()
            .map(|l| l.iter().map(|(_, i)| self.lines[*i].slope).collect());
        let bend = |(p, i): &(Point2, usize)| {
            let line = self.lines[*i].line;
            // It may have been drawn the other way round from the loop.
            if near(line.start, *p) {
                line.bulge
            } else {
                -line.bulge
            }
        };
        let bulges = loops.iter().map(|l| l.iter().map(bend).collect());
        if let Some(id) = self.editing
            && self.category == Category::FilledRegions
        {
            let looks = loops
                .iter()
                .map(|l| l.iter().map(|(_, i)| self.lines[*i].look).collect());
            let mut points = points;
            let shape = RegionShape {
                lines: match self.lines.iter().any(|l| l.look != EdgeLine::Usual) {
                    true => looks.collect(),
                    false => vec![],
                },
                bulges: match self.lines.iter().any(|l| l.line.is_arc()) {
                    true => bulges.collect(),
                    false => vec![],
                },
                outline: points.next().unwrap_or_default(),
                others: points.collect(),
            };
            doc.transact("Edit Boundary", |t| {
                t.set_region_shape(id, shape)?;
                t.change_type(id, type_id)
            })?;
            return Ok(id);
        }
        let Some(level) = self.level else {
            return invalid("the boundary is empty");
        };
        let boundary = Boundary {
            profile: self.arrow.map(Into::into).or(self.profile.clone()),
            bulges: match self.lines.iter().any(|l| l.line.is_arc()) {
                true => bulges.collect(),
                false => vec![],
            },
            loops: points.collect(),
            slopes: if self.lines.iter().any(|l| l.slope.is_some()) {
                slopes.collect()
            } else {
                vec![]
            },
        };
        if let (Some(id), Some(run)) = (self.editing, self.stair_run) {
            doc.transact("Edit Run", |t| t.set_stair_run(id, run, boundary))?;
            return Ok(id);
        }
        if let Some(id) = self.editing.filter(|_| self.is_of_stair()) {
            doc.transact("Edit Landings", |t| {
                t.set_stair_landings(id, Some(boundary))
            })?;
            return Ok(id);
        }
        if let Some(through) = self.settings.through {
            let Some(id) = self.editing else {
                return doc.transact("Opening", |t| t.create_opening_through(through, boundary));
            };
            doc.transact("Edit Boundary", |t| {
                // Straight down for now, as the old outline may not do for the new way.
                t.set_parameter(id, BuiltIn::SquareToSlope, Value::YesNo(false))?;
                t.set_shaft_boundary(id, boundary)?;
                let is_square = Value::YesNo(through.is_square);
                t.set_parameter(id, BuiltIn::SquareToSlope, is_square)
            })?;
            return Ok(id);
        }
        let picked = self.lines.iter().filter_map(|l| Some((l.line, l.wall?)));
        let picked: Vec<_> = picked.collect();
        if self.category == Category::Shafts {
            let top = self.settings.top();
            let Some(id) = self.editing else {
                return doc.transact("Shaft Opening", |t| {
                    let id = t.create_shaft(level, offset, top, boundary)?;
                    t.follow_walls(id, &picked)?;
                    Ok(id)
                });
            };
            let old = doc.wall_top(id)?;
            doc.transact("Edit Boundary", |t| {
                t.set_shaft_boundary(id, boundary)?;
                t.follow_walls(id, &picked)?;
                t.set_parameter(id, BuiltIn::BaseOffset, Value::Length(offset))?;
                // Keeps any offset from a level that has not changed.
                let level = |top| match top {
                    TopConstraint::Level { level, .. } => Some(level),
                    TopConstraint::Unconnected { .. } => None,
                };
                match level(top).is_some() && level(top) == level(old) {
                    true => Ok(()),
                    false => t.set_wall_top(id, top),
                }
            })?;
            return Ok(id);
        }
        if let Some(id) = self.editing {
            doc.transact("Edit Boundary", |t| {
                t.set_slab_boundary(id, boundary)?;
                t.follow_walls(id, &picked)?;
                t.change_type(id, type_id)?;
                t.set_slab_offset(id, offset)
            })?;
            return Ok(id);
        }
        let name = match self.category {
            Category::Roofs => "Roof",
            Category::Ceilings => "Ceiling",
            Category::Soffits => "Soffit",
            _ => "Floor",
        };
        doc.transact(name, |t| {
            let id = t.create_slab(type_id, level, offset, boundary)?;
            t.follow_walls(id, &picked)?;
            Ok(id)
        })
    }
}

fn near(a: Point2, b: Point2) -> bool {
    vec(a).distance(vec(b)) <= JOINED
}

/// The level of the plan that something is drawn on, if it is on one.
fn drafted_level(doc: &Document, id: ElementId) -> Result<Option<ElementId>> {
    let view = doc.drafted_plan(id);
    view.map(|view| Ok(doc.view_kind(view)?.level()))
        .transpose()
}

/// The highest level that is no higher than something, or else the lowest.
fn level_under(doc: &Document, z: f64) -> Option<ElementId> {
    let levels = doc.levels().into_iter();
    let levels = levels.filter_map(|id| Some((id, doc.elevation(id).ok()?)));
    let mut levels: Vec<_> = levels.collect();
    levels.sort_by(|a, b| a.1.total_cmp(&b.1));
    let under = levels.iter().rev().find(|(_, at)| *at <= z + 1.0);
    under.or(levels.first()).map(|(id, _)| *id)
}

fn is_square(plane: &Plane, on: Line2) -> bool {
    let ((x, y), (fx, fy)) = (on.direction_at(0.0), plane.forward());
    (fx * x + fy * y).abs() < 1e-6
}

/// An elevation or a section that looks squarely at an upright plane.
fn view_of(doc: &Document, on: Line2) -> Result<(Side, Plane)> {
    let facing = [Facing::South, Facing::North, Facing::East, Facing::West];
    let facing = facing.map(|f| (Side::Facing(f), Plane::facing(f)));
    let sections = doc.sections().into_iter().filter_map(|id| {
        let (line, _) = doc.section_cut(id).ok()?;
        let is_whole = doc.whole_side(Side::Section(id)) == Side::Section(id);
        let shows = is_whole && !doc.is_drafting_view(id);
        shows.then_some((Side::Section(id), Plane::section(line)))
    });
    let mut all = facing.into_iter().chain(sections);
    all.find(|(_, plane)| is_square(plane, on)).ok_or_else(|| {
        let why = "draw a section that looks straight at its work plane first, to edit it in";
        Error::InvalidValue(why.into())
    })
}

/// A line where its ends and its middle go.
fn carried(line: Line2, to: impl Fn(Point2) -> Result<Point2>) -> Result<Line2> {
    let (start, end) = (to(line.start)?, to(line.end)?);
    Ok(match line.is_arc() {
        true => Line2::through(start, to(line.at(line.length() / 2.0))?, end),
        false => Line2::new(start, end),
    })
}

/// Lines in the order that they follow each other, as one run for each that
/// does not meet the rest, or the lines that meet where others do already.
fn follow(lines: &[Line2]) -> std::result::Result<Vec<Vec<Line2>>, BTreeSet<usize>> {
    let at = |p: Point2| {
        let touching = move |(_, l): &(usize, &Line2)| near(l.start, p) || near(l.end, p);
        lines.iter().enumerate().filter(touching).map(|(i, _)| i)
    };
    let crowded = |l: &Line2| [l.start, l.end].iter().any(|p| at(*p).count() > 2);
    let faults = lines.iter().enumerate().filter(|(_, l)| crowded(l));
    let faults: BTreeSet<_> = faults.map(|(i, _)| i).collect();
    if !faults.is_empty() {
        return Err(faults);
    }
    let mut left: BTreeSet<_> = (0..lines.len()).collect();
    let mut runs = vec![];
    while let Some(first) = left.pop_first() {
        let mut run = std::collections::VecDeque::from([lines[first]]);
        while let Some(next) = at(run[run.len() - 1].end).find(|i| left.contains(i)) {
            left.remove(&next);
            let end = run[run.len() - 1].end;
            let line = match near(lines[next].start, end) {
                true => lines[next],
                false => lines[next].reversed(),
            };
            run.push_back(match line.start == end {
                true => line,
                false => line.with_end(0, end),
            });
        }
        while let Some(next) = at(run[0].start).find(|i| left.contains(i)) {
            left.remove(&next);
            let start = run[0].start;
            let line = match near(lines[next].end, start) {
                true => lines[next],
                false => lines[next].reversed(),
            };
            run.push_front(match line.end == start {
                true => line,
                false => line.with_end(1, start),
            });
        }
        runs.push(run.into());
    }
    Ok(runs)
}

/// Follows lines end to end into closed loops, as the start of each line and
/// which one it is. Also returns the lines that
/// end where no other does, or where more than two meet.
fn assemble(lines: &[Line2]) -> (Vec<Vec<(Point2, usize)>>, BTreeSet<usize>) {
    let meeting = |p: Point2| {
        let touching = move |(_, l): &(usize, &Line2)| near(l.start, p) || near(l.end, p);
        lines.iter().enumerate().filter(touching).map(|(i, _)| i)
    };
    let loose: BTreeSet<_> = (lines.iter().enumerate())
        .filter(|(_, l)| [l.start, l.end].iter().any(|p| meeting(*p).count() != 2))
        .map(|(i, _)| i)
        .collect();
    if !loose.is_empty() {
        return (vec![], loose);
    }
    let mut left: BTreeSet<_> = (0..lines.len()).collect();
    let mut loops = vec![];
    while let Some(first) = left.pop_first() {
        let mut points = vec![(lines[first].start, first)];
        let mut at = lines[first].end;
        while let Some(next) = meeting(at).find(|i| left.contains(i)) {
            left.remove(&next);
            points.push((at, next));
            let line = lines[next];
            at = if near(line.start, at) {
                line.end
            } else {
                line.start
            };
        }
        loops.push(points);
    }
    (loops, loose)
}

/// The face of the wall under the pointer, on the side it points to, moved
/// `out` from the wall.
fn face_under(walls: &[PlanWall], pointer: Pointer, out: f64) -> Option<(Line2, ElementId)> {
    let id = pick_wall(walls, pointer.at, pointer.reach)?;
    let wall = walls.iter().find(|w| w.id == id)?;
    let gap = |l: &Line2| nearest_on(*l, vec(pointer.at)).distance(vec(pointer.at));
    let mut faces = wall.faces;
    faces.sort_by(|a, b| gap(a).total_cmp(&gap(b)));
    let [near, far] = faces;
    // On the side away from its other face.
    let side = -near.left_of(far.start).signum();
    Some((near.offset_left(side * out), id))
}

fn invalid<T>(why: impl Into<String>) -> Result<T> {
    Err(Error::InvalidValue(why.into()))
}
