//! Tools that change walls already drawn.
//!
//! Each works out an [`Action`] from the pointer. The preview carries it out
//! and rolls it back, and a click carries out the same one for good.

use std::collections::BTreeSet;

use glam::DVec2;
use paramaxis_core::{
    Annotation, ArrayKeeps, ArrayStep, BuildingModel, Document, ElementId, Error, Line2, Point2,
    Result, Side, SlabShape, Transaction, Transform, WallShape,
};

use crate::geometry::{crossing, direction, fillet, keep, nearest_on, point, vec};
use crate::plan::{PlanWall, guides, pick_wall};
use crate::snap::{Request, Snap, SnapKind, SnapOverride, snap};
use crate::wall_tool::{Pointer, parse_length};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Op {
    Move,
    Copy,
    Rotate,
    MirrorPick,
    MirrorDraw,
    Offset,
    Align,
    TrimCorner,
    TrimSingle,
    TrimMultiple,
    Split,
    /// Rounds the corner between two walls.
    Fillet,
    /// Rows or rings of copies.
    Array,
    Scale,
}

impl Op {
    pub const ALL: [Self; 14] = [
        Self::Move,
        Self::Copy,
        Self::Rotate,
        Self::MirrorPick,
        Self::MirrorDraw,
        Self::Offset,
        Self::Align,
        Self::TrimCorner,
        Self::TrimSingle,
        Self::TrimMultiple,
        Self::Split,
        Self::Fillet,
        Self::Array,
        Self::Scale,
    ];

    /// Also the name of the undo step.
    pub fn name(self) -> &'static str {
        match self {
            Self::Move => "Move",
            Self::Copy => "Copy",
            Self::Rotate => "Rotate",
            Self::MirrorPick => "Mirror - Pick Axis",
            Self::MirrorDraw => "Mirror - Draw Axis",
            Self::Offset => "Offset",
            Self::Align => "Align",
            Self::TrimCorner => "Trim/Extend to Corner",
            Self::TrimSingle => "Trim/Extend Single",
            Self::TrimMultiple => "Trim/Extend Multiple",
            Self::Split => "Split Element",
            Self::Fillet => "Fillet",
            Self::Array => "Array",
            Self::Scale => "Scale",
        }
    }

    /// Whether it acts on the selection rather than on what is clicked.
    pub fn needs_selection(self) -> bool {
        matches!(
            self,
            Self::Move
                | Self::Copy
                | Self::Rotate
                | Self::MirrorPick
                | Self::MirrorDraw
                | Self::Array
                | Self::Scale
        )
    }

    /// Whether it works on what is drawn on an elevation, a section or a sheet.
    pub fn suits_sides(self) -> bool {
        matches!(
            self,
            Self::Move
                | Self::Copy
                | Self::Rotate
                | Self::MirrorPick
                | Self::MirrorDraw
                | Self::Array
                | Self::Scale
        )
    }

    /// Whether the user can ask for the original to be kept.
    pub fn can_copy(self) -> bool {
        matches!(
            self,
            Self::Rotate | Self::MirrorPick | Self::MirrorDraw | Self::Offset
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModifySettings {
    /// Keep the original, for the tools that [can](Op::can_copy).
    pub copy: bool,
    /// Move only horizontally or vertically.
    pub constrain: bool,
    /// Leave joined walls where they are.
    pub disjoin: bool,
    /// Keep placing copies.
    pub multiple: bool,
    /// How far Offset moves a wall.
    pub distance: f64,
    /// Radius of the corners that Fillet makes.
    pub radius: f64,
    /// How many there are in an array, the original included.
    pub count: u32,
    /// Whether the second click is where the last of an array goes, rather
    /// than the next.
    pub to_last: bool,
    /// Whether an array goes round a centre, rather than along a line.
    pub radial: bool,
    /// Whether an array stays one, so that the number in it can be changed.
    pub associate: bool,
    /// What Scale multiplies by.
    pub factor: f64,
    /// What Split leaves between the two parts.
    pub gap: f64,
    /// Whether Offset and Scale go by where is clicked, and not by a number.
    pub graphical: bool,
}

impl ModifySettings {
    pub fn new(op: Op) -> Self {
        Self {
            copy: op != Op::Rotate,
            constrain: false,
            disjoin: false,
            multiple: false,
            distance: 1000.0,
            radius: 1000.0,
            count: 3,
            to_last: false,
            radial: false,
            associate: true,
            factor: 2.0,
            gap: 0.0,
            graphical: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Action {
    /// Moves the selection, with or without its neighbours.
    Move(DVec2),
    Place {
        transform: Transform,
        copy: bool,
    },
    Offset {
        wall: ElementId,
        by: DVec2,
        copy: bool,
    },
    Align {
        wall: ElementId,
        by: DVec2,
    },
    Trim(Vec<(ElementId, Line2)>),
    Split(ElementId, Point2),
    SplitSection(ElementId, Point2),
    /// Replaces a wall's line, or makes another like it along a line.
    Relay {
        wall: ElementId,
        line: Line2,
        copy: bool,
    },
    /// So many copies, each this much further than the last.
    Row(DVec2, u32),
    /// The same in degrees about a centre.
    Ring(Point2, f64, u32),
    Scale(Point2, f64),
    /// New lines for two walls, and an arc to join them.
    Fillet([(ElementId, Line2); 2], Line2),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Nothing,
    /// A point or an element was picked, and the tool wants another.
    Picked,
    Changed {
        /// The elements to leave selected, if the selection should change.
        select: Option<Vec<ElementId>>,
        /// Whether the tool has finished, rather than being ready to go again.
        finished: bool,
    },
}

#[derive(Debug)]
pub struct ModifyTool {
    pub op: Op,
    pub settings: ModifySettings,
    /// Of the plan being worked in, whose imported drawings can be snapped to.
    pub level: Option<ElementId>,
    /// First point of a move, a ray or an axis.
    from: Option<Point2>,
    /// Centre of rotation, if the user has placed one.
    centre: Option<Point2>,
    placing_centre: bool,
    /// The wall picked first, and where.
    picked: Option<(ElementId, Point2)>,
    /// The line picked first, for Align.
    reference: Option<Line2>,
    snap: Option<Snap>,
    override_next: Option<SnapOverride>,
    typed: String,
    action: Option<Action>,
    preview: Vec<WallShape>,
    /// Boundaries of the floors, ceilings and roofs that would change.
    slabs: Vec<SlabShape>,
    /// Grids and sections that would change.
    lines: Vec<Line2>,
    guides: Vec<Line2>,
    readout: Option<(Point2, String)>,
    /// Lines that can be mirrored about where it is pointed at, besides those
    /// that it finds on plans for itself.
    pub axes: Vec<Line2>,
    /// The one that a click would mirror about.
    axis: Option<Line2>,
    /// Where it was last pointed at, if that was on an elevation or the like.
    on: Option<OnSide>,
    /// How what is drawn there would look.
    drawn: Vec<Annotation>,
}

/// A place on an elevation, a section or a sheet.
#[derive(Debug, Clone, Copy)]
pub struct OnSide {
    pub side: Side,
    /// How many millimetres each one on paper stands for.
    pub paper: f64,
    pub at: Point2,
    /// How far is near it.
    pub reach: f64,
}

impl ModifyTool {
    pub fn new(op: Op) -> Self {
        Self {
            op,
            settings: ModifySettings::new(op),
            level: None,
            from: None,
            centre: None,
            placing_centre: false,
            picked: None,
            reference: None,
            snap: None,
            override_next: None,
            typed: String::new(),
            action: None,
            preview: vec![],
            slabs: vec![],
            lines: vec![],
            guides: vec![],
            axes: vec![],
            axis: None,
            readout: None,
            on: None,
            drawn: vec![],
        }
    }

    /// Copies from a point that is already known, which is where they are held.
    pub fn holding(from: Point2) -> Self {
        Self {
            from: Some(from),
            ..Self::new(Op::Copy)
        }
    }

    // ---- What to show ----

    pub fn prompt(&self) -> &'static str {
        let started = self.from.is_some();
        match self.op {
            Op::Move | Op::Copy if !started => "Click a point to move from.",
            Op::Move | Op::Copy => "Click the new position, or type a distance and press Enter.",
            Op::Rotate if self.placing_centre => "Click the new centre of rotation.",
            Op::Rotate if !started => {
                "Click a point to turn from, or type an angle and press Enter."
            }
            Op::Rotate => "Click where that point should turn to.",
            Op::MirrorPick => "Click a wall or a straight line to mirror about.",
            Op::MirrorDraw if !started => "Click the start of the mirror axis.",
            Op::MirrorDraw => "Click the end of the mirror axis.",
            Op::Offset if self.settings.graphical && self.picked.is_none() => {
                "Click a wall to take hold of it."
            }
            Op::Offset if self.settings.graphical => "Click where that part of it should be.",
            Op::Offset => "Point to one side of a wall and click.",
            Op::Align if self.reference.is_none() => "Click the line to align to.",
            Op::Align => "Click the line to move into place.",
            Op::TrimCorner | Op::Fillet if self.picked.is_none() => {
                "Click the part of the first wall to keep."
            }
            Op::TrimCorner | Op::Fillet => "Click the part of the second wall to keep.",
            Op::TrimSingle | Op::TrimMultiple if self.picked.is_none() => {
                "Click the wall to trim or extend to."
            }
            Op::TrimSingle | Op::TrimMultiple => "Click the part of a wall to keep.",
            Op::Split => "Click where to split a wall or a section.",
            Op::Array if self.settings.radial && self.centre.is_none() => {
                "Click the centre of the ring."
            }
            Op::Array if !started => "Click a point to go from.",
            Op::Array if self.settings.to_last => "Click where the last one goes.",
            Op::Array => "Click where the next one goes.",
            Op::Scale if !self.settings.graphical || self.centre.is_none() => {
                "Click the point that stays where it is."
            }
            Op::Scale if !started => "Click another point of it, to measure from the first.",
            Op::Scale => "Click how far from the first point that one should be.",
        }
    }

    pub fn snap(&self) -> Option<Snap> {
        self.snap
    }

    pub fn preview(&self) -> &[WallShape] {
        &self.preview
    }

    pub fn preview_slabs(&self) -> &[SlabShape] {
        &self.slabs
    }

    pub fn preview_lines(&self) -> &[Line2] {
        &self.lines
    }

    /// Construction lines to draw, such as the mirror axis.
    pub fn guides(&self) -> &[Line2] {
        &self.guides
    }

    /// A distance or angle to show, and where.
    pub fn readout(&self) -> Option<(Point2, &str)> {
        self.readout.as_ref().map(|(p, text)| (*p, text.as_str()))
    }

    /// Centre of rotation, once known.
    pub fn centre(&self) -> Option<Point2> {
        self.centre
    }

    /// The elevation, section or sheet that it is being used on.
    pub fn side(&self) -> Option<Side> {
        self.on.map(|on| on.side)
    }

    /// How what is drawn there would look.
    pub fn drawn(&self) -> &[Annotation] {
        &self.drawn
    }

    /// The first point of a move, a ray or an axis.
    pub fn from(&self) -> Option<Point2> {
        self.from
    }

    // ---- Input ----

    /// The same as [`Self::pointer`] for what is drawn on an elevation, a
    /// section or a sheet. The place has been snapped already.
    pub fn side_pointer(
        &mut self,
        doc: &mut Document,
        model: &BuildingModel,
        selection: &BTreeSet<ElementId>,
        on: OnSide,
    ) {
        if self.op == Op::Rotate && self.centre.is_none() {
            self.centre = middle(doc, selection);
        }
        let mut at = on.at;
        let is_moving = matches!(self.op, Op::Move | Op::Copy);
        if let Some(from) = self.from.filter(|_| is_moving && self.settings.constrain) {
            match (at.x - from.x).abs() > (at.y - from.y).abs() {
                true => at.y = from.y,
                false => at.x = from.x,
            }
        }
        self.on = Some(on);
        self.snap = None;
        self.guides.clear();
        self.readout = None;
        let pointer = Pointer {
            at,
            reach: on.reach,
            orthogonal: false,
        };
        let snapped = Snap {
            point: at,
            kind: SnapKind::Free,
            wall: None,
            guides: [None; 2],
        };
        self.action = None;
        self.axis = self.axis_at(&[], &[], pointer);
        if self.check_place(doc, selection).is_ok() {
            self.action = self.plan(doc, &[], pointer, snapped);
        }
        self.drawn.clear();
        if let Some(action) = &self.action {
            let mut t = doc.begin("Preview");
            if let Ok(changed) = self.carry_out(&mut t, action, selection) {
                let all = t.written_on(on.side, on.paper, model).into_iter();
                let all = all.filter(|(id, _)| changed.contains(id));
                self.drawn = all.map(|(_, drawn)| drawn).collect();
            }
        }
    }

    /// Brings that up to date after something was typed.
    pub fn side_again(
        &mut self,
        doc: &mut Document,
        model: &BuildingModel,
        selection: &BTreeSet<ElementId>,
    ) {
        if let Some(on) = self.on {
            self.side_pointer(doc, model, selection, on);
        }
    }

    pub fn side_click(
        &mut self,
        doc: &mut Document,
        model: &BuildingModel,
        selection: &BTreeSet<ElementId>,
        on: OnSide,
    ) -> Result<Outcome> {
        self.side_pointer(doc, model, selection, on);
        self.check_place(doc, selection)?;
        if self.action.is_some() {
            return self.commit(doc, selection);
        }
        Ok(self.picked_point(on.at))
    }

    /// Asks for the next click to set the centre of rotation.
    pub fn place_centre(&mut self) {
        self.placing_centre = true;
        self.from = None;
    }

    pub fn override_snap(&mut self, mode: SnapOverride) {
        self.override_next = Some(mode);
    }

    /// Updates the snap and preview. The document comes back unchanged.
    pub fn pointer(
        &mut self,
        doc: &mut Document,
        walls: &[PlanWall],
        selection: &BTreeSet<ElementId>,
        pointer: Pointer,
    ) {
        if self.op == Op::Rotate && self.centre.is_none() {
            self.centre = middle(doc, selection);
        }
        let moving = matches!(self.op, Op::Move | Op::Copy)
            || (self.op == Op::Array && !self.settings.radial);
        let grids = guides(doc, self.level, pointer);
        let snapped = snap(
            walls,
            &Request {
                at: pointer.at,
                from: self.from.filter(|_| moving || self.op == Op::MirrorDraw),
                tolerance: pointer.reach,
                orthogonal: pointer.orthogonal || (moving && self.settings.constrain),
                rectangle: false,
                mode: self.override_next,
                points: &[],
                lines: &grids,
            },
        );
        // The rest pick whole walls, where a snap marker would mislead.
        let uses_points = moving
            || matches!(self.op, Op::Rotate | Op::MirrorDraw | Op::Array | Op::Scale)
            || (self.op == Op::Offset && self.settings.graphical && self.picked.is_some())
            || (self.op == Op::Split && snapped.kind != SnapKind::Nearest);
        self.snap = uses_points.then_some(snapped);
        self.guides.clear();
        self.readout = None;
        (self.on, self.action) = (None, None);
        self.drawn.clear();
        self.axis = self.axis_at(walls, &grids, pointer);
        if self.check_place(doc, selection).is_ok() {
            self.action = self.plan(doc, walls, pointer, snapped);
        }
        self.refresh_preview(doc, selection);
    }

    fn refresh_preview(&mut self, doc: &mut Document, selection: &BTreeSet<ElementId>) {
        self.preview.clear();
        self.slabs.clear();
        self.lines.clear();
        let Some(action) = &self.action else {
            return;
        };
        let mut t = doc.begin("Preview");
        let Ok(changed) = self.carry_out(&mut t, action, selection) else {
            return;
        };
        let slabs = changed.iter().filter_map(|id| t.slab_shape(*id).ok());
        self.slabs = slabs.collect();
        let grids = t.grids().into_iter().chain(t.reference_planes());
        let sections = t.sections().into_iter();
        let cuts = sections.flat_map(|id| {
            let path = t.section_path(id).unwrap_or_default();
            let sides = path.windows(2).map(|w| Line2::new(w[0], w[1]));
            sides.map(move |l| (id, l)).collect::<Vec<_>>()
        });
        let lines = grids.chain(cuts).filter(|(id, _)| changed.contains(id));
        self.lines = lines.map(|(_, line)| line).collect();
        let components = changed.iter().filter_map(|id| t.component_as_built(*id));
        let components: Vec<_> = components.collect();
        let strokes = components.iter().flat_map(|c| &c.strokes);
        self.lines
            .extend(strokes.map(|[(a, _), (b, _)]| Line2::new(*a, *b)));
        for prism in components.into_iter().flat_map(|c| c.prisms) {
            let next = prism.outline.iter().cycle().skip(1);
            let edges = prism.outline.iter().zip(next);
            self.lines.extend(edges.map(|(a, b)| Line2::new(*a, *b)));
        }
        // Doors and windows show as part of their walls.
        let changed: BTreeSet<_> = changed
            .into_iter()
            .map(|id| t.host_of(id).unwrap_or(id))
            .collect();
        // Joining everything at once is quicker than one by one past a few walls.
        self.preview = if changed.len() > 4 {
            let mut all = t.wall_shapes();
            changed.iter().filter_map(|id| all.remove(id)).collect()
        } else {
            let shapes = changed.iter().map(|id| t.wall_shape(*id));
            shapes.filter_map(Result::ok).collect()
        };
    }

    pub fn click(
        &mut self,
        doc: &mut Document,
        walls: &[PlanWall],
        selection: &BTreeSet<ElementId>,
        pointer: Pointer,
    ) -> Result<Outcome> {
        self.pointer(doc, walls, selection, pointer);
        self.override_next = None;
        self.check_place(doc, selection)?;
        if self.action.is_some() {
            return self.commit(doc, selection);
        }
        let Some(snapped) = self.snap else {
            return self.pick_first(walls, pointer);
        };
        if matches!(self.op, Op::Split | Op::Offset) {
            return Ok(Outcome::Nothing);
        }
        Ok(self.picked_point(snapped.point))
    }

    /// Takes a place as the next thing that it needs to know.
    fn picked_point(&mut self, at: Point2) -> Outcome {
        let ring = (self.op == Op::Array && self.settings.radial)
            || (self.op == Op::Scale && self.settings.graphical);
        if self.placing_centre || (ring && self.centre.is_none()) {
            self.placing_centre = false;
            self.centre = Some(at);
        } else if self.from.is_none() {
            self.from = Some(at);
        } else {
            return Outcome::Nothing;
        }
        Outcome::Picked
    }

    /// Checks that what is selected is on the view being pointed at, as places
    /// on one mean nothing on another.
    fn check_place(&self, doc: &Document, selection: &BTreeSet<ElementId>) -> Result<()> {
        let side = self.side();
        if side.is_some() && !self.op.suits_sides() {
            return invalid("that tool only works in floor plans");
        }
        let is_here = |id: &ElementId| doc.drafted_side(*id) == side;
        match !self.op.needs_selection() || selection.iter().all(is_here) {
            true => Ok(()),
            false => invalid("not all that is selected is drawn on this view"),
        }
    }

    fn pick_first(&mut self, walls: &[PlanWall], pointer: Pointer) -> Result<Outcome> {
        let trimming = matches!(
            self.op,
            Op::TrimCorner | Op::TrimSingle | Op::TrimMultiple | Op::Fillet
        );
        let Some(wall) = under(walls, pointer) else {
            return Ok(Outcome::Nothing);
        };
        match self.op {
            Op::Align if self.reference.is_none() => {
                self.reference = Some(line_near(wall, pointer.at));
                Ok(Outcome::Picked)
            }
            Op::Align => invalid("only parallel walls can be aligned"),
            Op::Offset if self.settings.graphical && self.picked.is_none() => {
                self.picked = Some((wall.id, pointer.at));
                Ok(Outcome::Picked)
            }
            _ if trimming && self.picked.is_none() => {
                self.picked = Some((wall.id, pointer.at));
                Ok(Outcome::Picked)
            }
            _ if trimming && self.picked.is_some_and(|(first, _)| first != wall.id) => {
                invalid("parallel walls have no corner to meet at")
            }
            _ => Ok(Outcome::Nothing),
        }
    }

    /// Enter: uses the typed distance or angle.
    pub fn enter(
        &mut self,
        doc: &mut Document,
        selection: &BTreeSet<ElementId>,
    ) -> Result<Outcome> {
        if self.typed.is_empty() {
            return Ok(Outcome::Nothing);
        }
        if self.op == Op::Rotate {
            let typed = std::mem::take(&mut self.typed);
            let Ok(degrees) = typed.parse::<f64>() else {
                return invalid(format!("{typed:?} is not an angle"));
            };
            let Some(centre) = self.centre.or_else(|| middle(doc, selection)) else {
                return Ok(Outcome::Nothing);
            };
            self.action = Some(self.rotation(centre, degrees));
        } else if parse_length(&self.typed).is_none() {
            let typed = std::mem::take(&mut self.typed);
            return invalid(format!("{typed:?} is not a distance"));
        }
        match self.action {
            Some(_) => self.commit(doc, selection),
            None => Ok(Outcome::Nothing),
        }
    }

    /// Adds to the typed distance or angle. Returns whether it was used.
    pub fn type_char(&mut self, c: char) -> bool {
        let used = match self.op {
            Op::Move | Op::Copy => {
                self.from.is_some()
                    && (c.is_ascii_digit() || c == '.' || (c == 'm' && !self.typed.is_empty()))
            }
            Op::Rotate => c.is_ascii_digit() || c == '.' || (c == '-' && self.typed.is_empty()),
            _ => false,
        };
        if used {
            self.typed.push(c);
        }
        used
    }

    pub fn backspace(&mut self) {
        self.typed.pop();
    }

    pub fn typed(&self) -> &str {
        &self.typed
    }

    /// Forgets what was picked. Returns false if there was nothing, so the
    /// tool should exit.
    pub fn escape(&mut self) -> bool {
        let busy = self.from.is_some()
            || (matches!(self.op, Op::Array | Op::Scale) && self.centre.is_some())
            || self.picked.is_some()
            || self.reference.is_some()
            || self.placing_centre
            || !self.typed.is_empty();
        self.restart();
        busy
    }

    /// Starts again with the same settings, as after an undo.
    pub fn restart(&mut self) {
        let settings = self.settings.clone();
        *self = Self {
            settings,
            ..Self::new(self.op)
        };
    }

    // ---- Working out what to do ----

    fn plan(
        &mut self,
        doc: &Document,
        walls: &[PlanWall],
        pointer: Pointer,
        snapped: Snap,
    ) -> Option<Action> {
        let target = snapped.point;
        match self.op {
            Op::Move | Op::Copy => {
                let from = self.from?;
                let mut by = vec(target) - vec(from);
                if let Some(length) = parse_length(&self.typed) {
                    by = by.normalize_or_zero() * length;
                }
                let to = point(vec(from) + by);
                self.guides.push(Line2::new(from, to));
                let shown = if self.typed.is_empty() {
                    format!("{:.0} mm", by.length())
                } else {
                    format!("{}|", self.typed)
                };
                self.readout = Some((to, shown));
                if by.length() < 1e-6 {
                    return None;
                }
                Some(if self.op == Op::Move {
                    Action::Move(by)
                } else {
                    let transform = Transform::translation(by.x, by.y);
                    Action::Place {
                        transform,
                        copy: true,
                    }
                })
            }
            Op::Rotate => {
                let centre = self.centre.filter(|_| !self.placing_centre)?;
                self.guides.push(Line2::new(centre, target));
                let Some(from) = self.from else {
                    if !self.typed.is_empty() {
                        self.readout = Some((centre, format!("{}|", self.typed)));
                    }
                    return None;
                };
                self.guides.push(Line2::new(centre, from));
                let angle = |p: Point2| {
                    let v = vec(p) - vec(centre);
                    v.y.atan2(v.x).to_degrees()
                };
                let mut turn = angle(target) - angle(from);
                turn = (turn + 180.0).rem_euclid(360.0) - 180.0;
                if matches!(
                    snapped.kind,
                    SnapKind::Free | SnapKind::Angle | SnapKind::Aligned
                ) {
                    turn = turn.round();
                    let step = (turn / 15.0).round() * 15.0;
                    if (turn - step).abs() <= 2.5 {
                        turn = step;
                    }
                }
                self.readout = Some((target, format!("{turn:.1}°").replace(".0°", "°")));
                (turn != 0.0).then(|| self.rotation(centre, turn))
            }
            Op::Array => {
                let steps = self.settings.count.saturating_sub(1);
                let share = match self.settings.to_last {
                    true => 1.0 / f64::from(steps.max(1)),
                    false => 1.0,
                };
                if !self.settings.radial {
                    let from = self.from?;
                    let by = vec(target) - vec(from);
                    self.guides.push(Line2::new(from, target));
                    self.readout = Some((target, format!("{:.0} mm", by.length())));
                    return (by.length() > 1e-6 && steps > 0)
                        .then_some(Action::Row(by * share, steps));
                }
                let centre = self.centre?;
                self.guides.push(Line2::new(centre, target));
                let from = self.from?;
                self.guides.push(Line2::new(centre, from));
                let angle = |p: Point2| {
                    let v = vec(p) - vec(centre);
                    v.y.atan2(v.x).to_degrees()
                };
                // All the way round, if it ends where it began.
                let mut turn = (angle(target) - angle(from)).rem_euclid(360.0).round();
                let mut share = share;
                if turn == 0.0 {
                    turn = 360.0;
                    share = 1.0 / f64::from(steps + 1);
                }
                self.readout = Some((target, format!("{turn:.0}°")));
                (steps > 0).then_some(Action::Ring(centre, turn * share, steps))
            }
            Op::Scale if self.settings.graphical => {
                let centre = self.centre?;
                self.guides.push(Line2::new(centre, target));
                let from = self.from?;
                self.guides.push(Line2::new(centre, from));
                let far = |p: Point2| (vec(p) - vec(centre)).length();
                let factor = far(target) / far(from);
                let shown = format!("× {:.3}", factor);
                let shown = shown.trim_end_matches('0').trim_end_matches('.');
                self.readout = Some((target, shown.into()));
                (far(from) > 1e-6 && factor > 1e-6 && (factor - 1.0).abs() > 1e-9)
                    .then_some(Action::Scale(centre, factor))
            }
            Op::Scale => {
                let factor = self.settings.factor;
                self.readout = Some((target, format!("× {factor}")));
                (factor > 0.0 && factor != 1.0).then_some(Action::Scale(target, factor))
            }
            Op::MirrorPick => {
                let axis = self.axis?;
                self.mirror(axis)
            }
            Op::MirrorDraw => self.mirror(Line2::new(self.from?, target)),
            Op::Offset => {
                let held = self.picked.filter(|_| self.settings.graphical);
                if self.settings.graphical && held.is_none() {
                    return None;
                }
                let wall = held.and_then(|(id, _)| walls.iter().find(|w| w.id == id));
                let wall = wall.or_else(|| {
                    under(
                        walls,
                        Pointer {
                            // Reaches as far as the wall will move, so either side can be shown.
                            reach: pointer
                                .reach
                                .max(self.settings.distance.abs().min(pointer.reach * 5.0)),
                            ..pointer
                        },
                    )
                })?;
                let line = wall.location_line;
                let left = match held {
                    Some((_, at)) => line.left_of(target) - line.left_of(at),
                    None => line.left_of(pointer.at).signum() * self.settings.distance,
                };
                if held.is_some() {
                    self.readout = Some((target, format!("{:.0} mm", left.abs())));
                    if left.abs() < 1e-6 {
                        return None;
                    }
                }
                let moved = line.offset_left(left);
                self.guides.push(moved);
                if line.is_arc() {
                    return (moved.length() > 1.0).then_some(Action::Relay {
                        wall: wall.id,
                        line: moved,
                        copy: self.settings.copy,
                    });
                }
                let by = direction(line).perp() * left;
                Some(Action::Offset {
                    wall: wall.id,
                    by,
                    copy: self.settings.copy,
                })
            }
            Op::Align => {
                let reference = self.reference;
                self.guides.extend(reference);
                let wall = under(walls, pointer)?;
                let line = line_near(wall, pointer.at);
                self.guides.push(line);
                let reference = reference?;
                let curved = reference.is_arc() || line.is_arc();
                if curved || crossing(reference, line).is_some() {
                    return None;
                }
                let across = direction(reference).perp();
                let by = across * (vec(reference.start) - vec(line.start)).dot(across);
                (by.length() > 1e-6).then_some(Action::Align { wall: wall.id, by })
            }
            Op::TrimCorner | Op::TrimSingle | Op::TrimMultiple | Op::Fillet => {
                let wall = under(walls, pointer)?;
                let Some((first, first_at)) = self.picked else {
                    self.guides.push(wall.location_line);
                    return None;
                };
                let first_line = doc.wall_geometry(first).ok()?.location_line;
                self.guides.push(first_line);
                if wall.id == first {
                    return None;
                }
                let second = wall.location_line;
                let meet = vec(first_line.crossing(second, pointer.at)?);
                if self.op == Op::Fillet {
                    let kept = [(first_line, first_at), (second, pointer.at)];
                    let ([a, b], arc) = fillet(kept, meet, self.settings.radius)?;
                    return Some(Action::Fillet([(first, a), (wall.id, b)], arc));
                }
                let mut lines = vec![(wall.id, keep(wall.location_line, pointer.at, meet))];
                if self.op == Op::TrimCorner {
                    lines.push((first, keep(first_line, first_at, meet)));
                }
                Some(Action::Trim(lines))
            }
            Op::Split => {
                let Some(wall) = under(walls, pointer) else {
                    let mut sections = doc.sections().into_iter();
                    let id = sections.find(|id| {
                        let path = doc.section_path(*id).unwrap_or_default();
                        let mut sides = path.windows(2).map(|w| Line2::new(w[0], w[1]));
                        sides.any(|l| {
                            Line2::new(l.nearest(target), target).length() <= pointer.reach
                        })
                    })?;
                    return Some(Action::SplitSection(id, target));
                };
                let at = nearest_on(wall.location_line, vec(target));
                let line = wall.location_line;
                let (x, y) = line.direction_at(line.distance_along(point(at)));
                let across = DVec2::new(x, y).perp() * 200.0;
                self.guides
                    .push(Line2::new(point(at - across), point(at + across)));
                Some(Action::Split(wall.id, point(at)))
            }
        }
    }

    fn rotation(&self, centre: Point2, degrees: f64) -> Action {
        Action::Place {
            transform: Transform::rotation(centre, degrees.to_radians()),
            copy: self.settings.copy,
        }
    }

    /// The straight line to mirror about at a place: whichever is nearest of a
    /// wall and the lines that are near it.
    fn axis_at(&self, walls: &[PlanWall], guides: &[Line2], pointer: Pointer) -> Option<Line2> {
        if self.op != Op::MirrorPick {
            return None;
        }
        let at = vec(pointer.at);
        let gap = |line: Line2| nearest_on(line, at).distance(at);
        let wall = under(walls, pointer).map(|w| (gap(line_near(w, pointer.at)), w.location_line));
        let lines = guides.iter().chain(&self.axes);
        let lines = lines.filter(|l| !l.is_arc() && l.length() > 1e-6);
        let lines = lines.map(|l| (gap(*l), *l));
        let near = lines.filter(|(gap, _)| *gap <= pointer.reach);
        // The first of those as near, so a wall rather than a grid along it.
        let found = wall.into_iter().chain(near);
        let (_, line) = found.min_by(|a, b| a.0.total_cmp(&b.0))?;
        (!line.is_arc()).then(|| no_longer(line, at))
    }

    fn mirror(&mut self, axis: Line2) -> Option<Action> {
        self.guides.push(axis);
        Some(Action::Place {
            transform: Transform::mirror(axis).ok()?,
            copy: self.settings.copy,
        })
    }

    // ---- Doing it ----

    fn commit(&mut self, doc: &mut Document, selection: &BTreeSet<ElementId>) -> Result<Outcome> {
        self.drawn.clear();
        let Some(action) = self.action.take() else {
            return Ok(Outcome::Nothing);
        };
        let name = self.op.name();
        let changed = doc.transact(name, |t| self.carry_out(t, &action, selection))?;
        self.typed.clear();
        self.preview.clear();
        self.slabs.clear();
        self.lines.clear();
        let finished = match self.op {
            Op::Copy => !self.settings.multiple,
            op => op.needs_selection(),
        };
        if self.op != Op::TrimMultiple {
            self.picked = None;
        }
        self.reference = None;
        let copied = matches!(
            action,
            Action::Place { copy: true, .. } | Action::Row(..) | Action::Ring(..)
        );
        // Further copies are all taken from the original.
        let select = (copied && finished).then_some(changed);
        Ok(Outcome::Changed { select, finished })
    }

    /// Whether what is copied can be kept together. Writing and grids cannot.
    fn associates(&self, doc: &Document, selection: &BTreeSet<ElementId>) -> bool {
        self.settings.associate && doc.can_group(selection)
    }

    /// Makes the change. Returns the elements that were changed or created.
    fn carry_out(
        &self,
        t: &mut Transaction<'_>,
        action: &Action,
        selection: &BTreeSet<ElementId>,
    ) -> Result<Vec<ElementId>> {
        let shift = |by: DVec2| Transform::translation(by.x, by.y);
        let slide = |t: &mut Transaction<'_>, ids: &BTreeSet<ElementId>, by: DVec2| {
            if self.settings.disjoin {
                t.transform(ids, &shift(by))
            } else {
                t.move_joined(ids, by.x, by.y)
            }
        };
        let chosen = || selection.iter().copied().collect();
        match action {
            Action::Move(by) => {
                slide(t, selection, *by)?;
                Ok(chosen())
            }
            Action::Row(by, steps) if self.associates(t, selection) => {
                let step = ArrayStep::Row(Point2::new(by.x, by.y));
                let keeps = match self.settings.to_last {
                    true => ArrayKeeps::Whole,
                    false => ArrayKeeps::Step,
                };
                t.create_array(selection, step, steps + 1, keeps)
            }
            Action::Ring(centre, degrees, steps) if self.associates(t, selection) => {
                let round = (degrees * f64::from(steps + 1) - 360.0).abs() < 1e-6;
                let keeps = match (round, self.settings.to_last) {
                    (true, _) => ArrayKeeps::Circle,
                    (_, true) => ArrayKeeps::Whole,
                    _ => ArrayKeeps::Step,
                };
                let step = ArrayStep::Ring(*centre, *degrees);
                t.create_array(selection, step, steps + 1, keeps)
            }
            Action::Row(by, count) => {
                let mut made = vec![];
                for i in 1..=*count {
                    made.extend(t.copy(selection, &shift(*by * f64::from(i)))?);
                }
                Ok(made)
            }
            Action::Ring(centre, degrees, count) => {
                let mut made = vec![];
                for i in 1..=*count {
                    let turn = (degrees * f64::from(i)).to_radians();
                    made.extend(t.copy(selection, &Transform::rotation(*centre, turn))?);
                }
                Ok(made)
            }
            Action::Scale(about, by) => {
                t.scale(selection, *about, *by)?;
                Ok(chosen())
            }
            Action::Place {
                transform,
                copy: true,
            } => t.copy(selection, transform),
            Action::Place { transform, .. } => {
                t.transform(selection, transform)?;
                Ok(chosen())
            }
            Action::Offset { wall, by, copy } => {
                let wall = BTreeSet::from([*wall]);
                if *copy {
                    t.copy(&wall, &shift(*by))
                } else {
                    slide(t, &wall, *by)?;
                    Ok(wall.into_iter().collect())
                }
            }
            Action::Align { wall, by } => {
                slide(t, &BTreeSet::from([*wall]), *by)?;
                Ok(vec![*wall])
            }
            Action::Trim(lines) => {
                for (wall, line) in lines {
                    t.set_wall_line(*wall, *line)?;
                }
                Ok(lines.iter().map(|(wall, _)| *wall).collect())
            }
            Action::Relay { wall, line, copy } => {
                if *copy {
                    return t.create_wall_like(*wall, *line).map(|id| vec![id]);
                }
                t.set_wall_line(*wall, *line)?;
                Ok(vec![*wall])
            }
            Action::Fillet(lines, arc) => {
                for (wall, line) in lines {
                    t.set_wall_line(*wall, *line)?;
                }
                let corner = t.create_wall_like(lines[0].0, *arc)?;
                Ok(vec![lines[0].0, lines[1].0, corner])
            }
            Action::SplitSection(id, at) => {
                t.split_section(*id, *at)?;
                Ok(vec![*id])
            }
            Action::Split(wall, at) => {
                let rest = match self.settings.gap > 0.0 {
                    true => t.split_with_gap(*wall, *at, self.settings.gap)?,
                    false => t.split_wall(*wall, *at)?,
                };
                Ok(vec![*wall, rest])
            }
        }
    }
}

fn invalid<T>(why: impl Into<String>) -> Result<T> {
    Err(Error::InvalidValue(why.into()))
}

fn under(walls: &[PlanWall], pointer: Pointer) -> Option<&PlanWall> {
    let id = pick_wall(walls, pointer.at, pointer.reach)?;
    walls.iter().find(|w| w.id == id)
}

/// The part of a line round a place, if it is too long to draw all of.
fn no_longer(line: Line2, at: DVec2) -> Line2 {
    const LONGEST: f64 = 100_000.0;
    if line.length() <= LONGEST {
        return line;
    }
    let middle = nearest_on(line, at);
    let by = direction(line) * (LONGEST / 2.0);
    Line2::new(point(middle - by), point(middle + by))
}

/// Whichever of a wall's location line and faces is nearest.
fn line_near(wall: &PlanWall, at: Point2) -> Line2 {
    let [exterior, interior] = wall.faces;
    let gap = |line: &Line2| nearest_on(*line, vec(at)).distance(vec(at));
    [wall.location_line, exterior, interior]
        .into_iter()
        .min_by(|a, b| gap(a).total_cmp(&gap(b)))
        .unwrap_or(wall.location_line)
}

/// Middle of the walls' extent, which is where Rotate turns about by default.
fn middle(doc: &Document, ids: &BTreeSet<ElementId>) -> Option<Point2> {
    let ends = ids.iter().flat_map(|id| match doc.drafted_side(*id) {
        Some(_) => doc.drafted_points(*id),
        None => doc.plan_extent(*id),
    });
    let ends = ends.map(vec);
    let (low, high) = ends.fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(a, b), p| {
        (a.min(p), b.max(p))
    });
    (low.x <= high.x).then(|| point((low + high) / 2.0))
}
