//! Sketch mode: drawing the boundary of a floor, ceiling, roof or shaft, or
//! changing that of a region.

use std::collections::BTreeSet;

use paramaxis_core::{
    Boundary, BuiltIn, Category, Document, EdgeLine, ElementId, Error, Line2, Point2, RegionShape,
    Result, RoofProfile, Side, TopConstraint, Value,
};

use crate::geometry::{keep, nearest_on, point, vec};
use crate::plan::{PlanWall, guides, pick_wall};
use crate::shapes::{Drawn, Shape, tangent_at};
use crate::snap::{Request, Snap, SnapOverride, snap};
use crate::wall_tool::{Pointer, parse_length};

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
    Trim,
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
    /// Number of sides of a polygon.
    pub sides: u32,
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
            sides: 6,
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

#[derive(Debug, Clone, Copy, PartialEq)]
struct SketchLine {
    line: Line2,
    slope: Option<f64>,
    /// What an edge of a region is drawn in.
    look: EdgeLine,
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
    undo: Vec<Vec<SketchLine>>,
    redo: Vec<Vec<SketchLine>>,
    from: Option<Point2>,
    /// The second click of a shape that takes three.
    second: Option<Point2>,
    picked: Option<(usize, Point2)>,
    selected: BTreeSet<usize>,
    /// Whether clicks add to what is selected, or take from it.
    pub adding: bool,
    /// Lines that stopped the sketch from being finished.
    faults: BTreeSet<usize>,
    snap: Option<Snap>,
    override_next: Option<SnapOverride>,
    typed: String,
    preview: Vec<Line2>,
    /// Of a roof shaped from the side, which is kept as it is.
    profile: Option<RoofProfile>,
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
            undo: vec![],
            redo: vec![],
            from: None,
            second: None,
            picked: None,
            selected: BTreeSet::new(),
            adding: false,
            faults: BTreeSet::new(),
            snap: None,
            override_next: None,
            typed: String::new(),
            preview: vec![],
            profile: None,
        }
    }

    /// Reopens the boundary of something already built.
    pub fn edit(doc: &Document, id: ElementId) -> Result<Self> {
        let category = doc.category(id)?;
        if let Ok(shape) = doc.region_shape(id) {
            return Self::edit_region(doc, id, shape);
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
        } else {
            settings.offset = doc.slab_offset(id)?;
        }
        let lines = loops.iter().enumerate().flat_map(|(i, l)| {
            let next = l.iter().cycle().skip(1);
            let slopes = slopes.get(i).cloned().unwrap_or(vec![None; l.len()]);
            let bulges = bulges.get(i).cloned().unwrap_or(vec![0.0; l.len()]);
            let lines = l.iter().zip(next).zip(slopes).zip(bulges);
            lines
                .map(|(((a, b), slope), bulge)| SketchLine {
                    line: Line2::arc(*a, *b, bulge),
                    slope,
                    look: EdgeLine::Usual,
                })
                .collect::<Vec<_>>()
        });
        Ok(Self {
            mode: SketchMode::Select,
            level: Some(doc.slab_level(id)?),
            editing: Some(id),
            profile,
            lines: lines.collect(),
            ..Self::new(category, settings)
        })
    }

    fn edit_region(doc: &Document, id: ElementId, shape: &RegionShape) -> Result<Self> {
        let level = match doc.region_plan(id) {
            Some(view) => Some(doc.view_kind(view)?.level()),
            None => None,
        };
        let settings = SketchSettings::new(Category::FilledRegions, doc.type_of(id)?);
        let lines = shape.edges().into_iter().flatten();
        let lines = lines.map(|(line, look)| SketchLine {
            line,
            slope: None,
            look,
        });
        Ok(Self {
            mode: SketchMode::Select,
            level,
            side: doc.region_side(id),
            editing: Some(id),
            lines: lines.collect(),
            ..Self::new(Category::FilledRegions, settings)
        })
    }

    // ---- What to show ----

    pub fn prompt(&self) -> &'static str {
        match (self.mode, self.from.is_some() || self.picked.is_some()) {
            (SketchMode::Select, _) => {
                "Click a line to select it, with Ctrl or Cmd for more. Finish when the boundary is closed."
            }
            (SketchMode::Draw(shape), _) => {
                let clicks = [self.from.is_some(), self.second.is_some()];
                shape.prompt(clicks.into_iter().filter(|c| *c).count())
            }
            (SketchMode::PickWalls, _) => "Point to one side of a wall and click.",
            (SketchMode::Trim, false) => "Click the part of the first line to keep.",
            (SketchMode::Trim, true) => "Click the part of the second line to keep.",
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
            slope: slope.filter(|_| self.category == Category::Roofs),
            look: EdgeLine::Usual,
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
    }

    pub fn override_snap(&mut self, mode: SnapOverride) {
        self.override_next = Some(mode);
    }

    /// Forgets what is half drawn.
    fn stop(&mut self) {
        self.from = None;
        self.second = None;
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
        }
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
        self.follow(walls, (&[], &guides(doc, Some(level), pointer)), pointer);
    }

    /// The same on an elevation or a section, with what there is to snap to.
    pub fn side_pointer(&mut self, to: (&[Point2], &[Line2]), pointer: Pointer) {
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
            SketchMode::Draw(shape) => {
                let line = shape != Shape::Rectangle;
                let bending = shape == Shape::EndsArc && self.second.is_some();
                let guides = guides.iter().copied();
                let lines: Vec<_> = self.lines().into_iter().chain(guides).collect();
                let found = snap(
                    walls,
                    &Request {
                        at: pointer.at,
                        from: self.from.filter(|_| !bending),
                        tolerance: pointer.reach,
                        orthogonal: pointer.orthogonal && line,
                        rectangle: !line,
                        mode: self.override_next,
                        points,
                        lines: &lines,
                    },
                );
                self.snap = Some(found);
                self.preview = self.drawn().map_or(vec![], |d| d.lines());
            }
            SketchMode::PickWalls => {
                self.preview
                    .extend(face_under(walls, pointer, self.settings.overhang));
            }
            SketchMode::Trim => {
                if let Some(lines) = self.trimmed(pointer) {
                    self.preview.extend(lines.map(|(_, line)| line));
                }
            }
            SketchMode::Select => {}
        }
    }

    /// What is being drawn, with the pointer as its last point.
    fn drawn(&self) -> Option<Drawn> {
        let (SketchMode::Draw(shape), Some(from)) = (self.mode, self.from) else {
            return None;
        };
        let lines = self.lines.iter();
        Some(Drawn {
            shape,
            from,
            second: self.second,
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
            SketchMode::Draw(_) if self.from.is_none() => {
                self.from = self.snap.map(|s| s.point);
            }
            SketchMode::Draw(_) => self.place(),
            SketchMode::PickWalls => {
                if let Some(line) = face_under(walls, pointer, self.settings.overhang) {
                    self.record();
                    self.add_picked(line);
                }
            }
            SketchMode::Trim => self.trim(pointer)?,
            SketchMode::Select => {
                let under = self.line_under(pointer);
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
        let lines = drawn.lines();
        if lines.iter().any(|l| l.length() < JOINED) {
            return;
        }
        if !drawn.is_last() {
            self.second = Some(drawn.target());
            self.typed.clear();
            return;
        }
        let end = lines[0].end;
        // A line back to where others meet has closed the boundary.
        let closes = !drawn.shape.chains()
            || (self.lines.iter())
                .flat_map(|l| [l.line.start, l.line.end])
                .any(|p| near(p, end));
        self.record();
        let drawn: Vec<_> = lines.into_iter().map(|l| self.sloped(l)).collect();
        self.lines.extend(drawn);
        self.stop();
        self.from = (!closes).then_some(end);
    }

    /// Enter: draws a line of the typed length.
    pub fn enter(&mut self) -> Result<()> {
        if self.typed.is_empty() {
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
        let drawing = self.drawn().is_some_and(|d| d.shape != Shape::Rectangle);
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
        self.undo.push(self.lines.clone());
        self.redo.clear();
        self.faults.clear();
    }

    pub fn undo(&mut self) {
        if let Some(lines) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.lines, lines));
            self.moved_in_history();
        }
    }

    pub fn redo(&mut self) {
        if let Some(lines) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.lines, lines));
            self.moved_in_history();
        }
    }

    fn moved_in_history(&mut self) {
        self.stop();
        self.selected.clear();
        self.faults.clear();
    }

    // ---- Picking and trimming ----

    /// Adds a wall's face, running it and its neighbours together at corners.
    fn add_picked(&mut self, mut new: Line2) {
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
        self.lines.push(self.sloped(new));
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

    fn trim(&mut self, pointer: Pointer) -> Result<()> {
        let Some(under) = self.line_under(pointer) else {
            return Ok(());
        };
        if self.picked.is_none() {
            self.picked = Some((under, pointer.at));
            return Ok(());
        }
        let Some(lines) = self.trimmed(pointer) else {
            return invalid("those lines have no corner to meet at");
        };
        self.record();
        for (i, line) in lines {
            self.lines[i].line = line;
        }
        self.picked = None;
        Ok(())
    }

    // ---- Finishing ----

    /// Builds the element, or says what is wrong and marks the lines at fault.
    pub fn finish(&mut self, doc: &mut Document) -> Result<ElementId> {
        self.stop();
        self.faults.clear();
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
            profile: self.profile.clone(),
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
        if self.category == Category::Shafts {
            let top = self.settings.top();
            let Some(id) = self.editing else {
                return doc.transact("Shaft Opening", |t| {
                    t.create_shaft(level, offset, top, boundary)
                });
            };
            let old = doc.wall_top(id)?;
            doc.transact("Edit Boundary", |t| {
                t.set_shaft_boundary(id, boundary)?;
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
                t.change_type(id, type_id)?;
                t.set_slab_offset(id, offset)
            })?;
            return Ok(id);
        }
        let name = match self.category {
            Category::Roofs => "Roof",
            Category::Ceilings => "Ceiling",
            _ => "Floor",
        };
        doc.transact(name, |t| t.create_slab(type_id, level, offset, boundary))
    }
}

fn near(a: Point2, b: Point2) -> bool {
    vec(a).distance(vec(b)) <= JOINED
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
fn face_under(walls: &[PlanWall], pointer: Pointer, out: f64) -> Option<Line2> {
    let id = pick_wall(walls, pointer.at, pointer.reach)?;
    let wall = walls.iter().find(|w| w.id == id)?;
    let gap = |l: &Line2| nearest_on(*l, vec(pointer.at)).distance(vec(pointer.at));
    let mut faces = wall.faces;
    faces.sort_by(|a, b| gap(a).total_cmp(&gap(b)));
    let [near, far] = faces;
    // On the side away from its other face.
    let side = -near.left_of(far.start).signum();
    Some(near.offset_left(side * out))
}

fn invalid<T>(why: impl Into<String>) -> Result<T> {
    Err(Error::InvalidValue(why.into()))
}
