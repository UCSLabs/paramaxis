//! Draws stairs and ramps a run at a time, and railings along a path.

use paramaxis_core::{
    BuiltIn, ComponentShape, Document, ElementId, Error, Line2, Point2, Result, TopConstraint,
    Transaction, Value, risers_in,
};

use crate::geometry::{point, vec};
use crate::plan::{PlanWall, guides};
use crate::snap::{Request, Snap, SnapOverride, snap};
use crate::wall_tool::Pointer;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StairSettings {
    pub type_id: ElementId,
    pub width: f64,
    /// Go up to the next level, if there is one.
    pub to_next_level: bool,
    /// How far up to go otherwise.
    pub height: f64,
    /// Winds round a centre, and which way.
    pub spiral: bool,
    pub clockwise: bool,
    /// Steps carry on round corners, in place of landings.
    pub winders: bool,
}

impl StairSettings {
    pub fn new(type_id: ElementId) -> Self {
        Self {
            type_id,
            width: 1000.0,
            to_next_level: true,
            height: 3000.0,
            spiral: false,
            clockwise: false,
            winders: false,
        }
    }
}

/// What something on a level goes up to, and how high that is: the next level
/// if that is wanted and there is one, or else a height.
pub(crate) fn top_of(
    doc: &Document,
    level: ElementId,
    to_next_level: bool,
    height: f64,
) -> (TopConstraint, f64) {
    let here = doc.elevation(level).unwrap_or_default();
    let levels = doc.levels().into_iter();
    let heights = levels.filter_map(|l| Some((l, doc.elevation(l).ok()? - here)));
    let next = heights
        .filter(|(_, up)| *up > 1.0)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    match next.filter(|_| to_next_level) {
        Some((level, up)) => (TopConstraint::Level { level, offset: 0.0 }, up),
        None => (TopConstraint::Unconnected { height }, height),
    }
}

pub(crate) fn find_snap(
    doc: &Document,
    level: ElementId,
    walls: &[PlanWall],
    pointer: Pointer,
    from: Option<Point2>,
    mode: Option<SnapOverride>,
) -> Snap {
    find_snap_with(doc, level, walls, pointer, from, (mode, &[]))
}

/// The same with more lines to snap to.
pub(crate) fn find_snap_with(
    doc: &Document,
    level: ElementId,
    walls: &[PlanWall],
    pointer: Pointer,
    from: Option<Point2>,
    (mode, lines): (Option<SnapOverride>, &[Line2]),
) -> Snap {
    let mut grids = guides(doc, Some(level), pointer);
    grids.extend(lines);
    snap(
        walls,
        &Request {
            at: pointer.at,
            from,
            tolerance: pointer.reach,
            orthogonal: pointer.orthogonal,
            rectangle: false,
            mode,
            points: &[],
            lines: &grids,
        },
    )
}

#[derive(Debug)]
pub struct StairTool {
    pub settings: StairSettings,
    level: Option<ElementId>,
    runs: Vec<Line2>,
    from: Option<Point2>,
    snap: Option<Snap>,
    override_next: Option<SnapOverride>,
    preview: Option<ComponentShape>,
    readout: Option<(Point2, String)>,
    /// The stair that is being drawn again, and what it goes up to.
    redraws: Option<(ElementId, TopConstraint, f64)>,
}

impl StairTool {
    pub fn new(settings: StairSettings) -> Self {
        Self {
            settings,
            level: None,
            runs: vec![],
            from: None,
            snap: None,
            override_next: None,
            preview: None,
            readout: None,
            redraws: None,
        }
    }

    /// Draws a stair that is there again. It keeps all but its runs.
    pub fn redraw(doc: &Document, id: ElementId) -> Result<Self> {
        let drawn = doc.stair_drawn(id)?;
        let settings = StairSettings {
            type_id: drawn.type_id,
            width: drawn.width,
            to_next_level: false,
            height: drawn.height,
            spiral: drawn.spiral,
            clockwise: drawn.clockwise,
            winders: drawn.winders,
        };
        Ok(Self {
            level: Some(drawn.level),
            redraws: Some((id, drawn.top, drawn.height)),
            ..Self::new(settings)
        })
    }

    pub fn is_redrawing(&self) -> bool {
        self.redraws.is_some()
    }

    /// What the top follows, and how high it is.
    fn top(&self, doc: &Document, level: ElementId) -> (TopConstraint, f64) {
        match self.redraws {
            Some((_, top, height)) => (top, height),
            None => top_of(
                doc,
                level,
                self.settings.to_next_level,
                self.settings.height,
            ),
        }
    }

    /// Puts what was drawn in place of what is drawn again, if anything.
    fn replace(&self, t: &mut Transaction<'_>, made: ElementId) -> Result<ElementId> {
        match self.redraws {
            Some((old, ..)) => t.redraw_stair(old, made).map(|()| old),
            None => Ok(made),
        }
    }

    pub fn prompt(&self) -> &'static str {
        if self.settings.spiral {
            return match self.from {
                None => "Click the centre of the spiral.",
                Some(_) => "Click the foot of the stair, on the middle of its width.",
            };
        }
        match (self.from, self.runs.len()) {
            (Some(_), _) => "Click the top of the run.",
            (None, 0) => "Click the foot of the first run.",
            (None, _) if self.settings.winders => {
                "Click the foot of the next run, round the corner or back beside the last; steps \
                 join them. Enter finishes early."
            }
            (None, _) => {
                "Click the foot of the next run; a landing joins them. Enter finishes early."
            }
        }
    }

    pub fn preview(&self) -> Option<&ComponentShape> {
        self.preview.as_ref()
    }

    pub fn snap(&self) -> Option<Snap> {
        self.snap
    }

    /// How far there is to go, and where to say so.
    pub fn readout(&self) -> Option<&(Point2, String)> {
        self.readout.as_ref()
    }

    pub fn override_snap(&mut self, mode: SnapOverride) {
        self.override_next = Some(mode);
    }

    /// What is still to climb after some runs: risers, or for a ramp
    /// millimetres of length.
    fn remaining(&self, doc: &Document, level: ElementId, runs: &[Line2]) -> Result<f64> {
        let rules = doc.stair_rules(self.settings.type_id)?;
        let (_, height) = self.top(doc, level);
        Ok(if rules.is_ramp() {
            let lengths = runs.iter().map(|r| r.length());
            height * rules.run_per_rise - lengths.sum::<f64>()
        } else {
            let used = risers_in(&rules, runs, self.settings.width, self.settings.winders);
            f64::from(rules.risers(height)) - f64::from(used)
        })
    }

    /// Puts the foot of a run that goes back beside the last one level with the
    /// end of it, so that steps can go round from one to the other.
    fn line_up(&mut self, reach: f64) {
        let is_next = self.settings.winders && !self.settings.spiral && self.from.is_none();
        let (Some(last), Some(snap)) = (self.runs.last(), &mut self.snap) else {
            return;
        };
        let along = (vec(last.end) - vec(last.start)).normalize_or_zero();
        let by = vec(snap.point) - vec(last.end);
        let on = by.dot(along);
        let aside = (by - along * on).length();
        let width = self.settings.width;
        let is_beside = aside > width * 0.9 && aside <= width * 2.0;
        if is_next && is_beside && on.abs() <= reach.max(width / 4.0) {
            // No nearer than side by side.
            let out = (by - along * on) / aside * aside.max(width);
            snap.point = point(vec(last.end) + out);
        }
    }

    /// The run that a click would add, a whole number of treads long.
    fn next_run(&self, doc: &Document, level: ElementId) -> Result<Option<Line2>> {
        let (Some(from), Some(snap)) = (self.from, self.snap) else {
            return Ok(None);
        };
        let rules = doc.stair_rules(self.settings.type_id)?;
        let towards = vec(snap.point) - vec(from);
        let along = towards.normalize_or_zero();
        let run = |length: f64| Line2::new(from, point(vec(from) + along * length));
        let left = self.remaining(doc, level, &self.runs)?;
        let length = if rules.is_ramp() {
            towards.length().min(left)
        } else {
            let treads = (towards.length() / rules.tread).round().max(1.0);
            // Going round the corner to it may climb some of the way.
            let mut runs = self.runs.clone();
            runs.push(run(rules.tread));
            let least = left - self.remaining(doc, level, &runs)?;
            rules.tread * treads.min((left - least + 1.0).max(1.0))
        };
        if length < 1.0 || along.length() < 0.5 {
            return Ok(None);
        }
        Ok(Some(run(length)))
    }

    pub fn pointer(
        &mut self,
        doc: &mut Document,
        level: ElementId,
        walls: &[PlanWall],
        pointer: Pointer,
    ) {
        if self.level.is_some_and(|l| l != level) {
            return;
        }
        self.snap = Some(find_snap(
            doc,
            level,
            walls,
            pointer,
            self.from,
            self.override_next,
        ));
        self.line_up(pointer.reach);
        self.preview = None;
        self.readout = None;
        if self.settings.spiral {
            if let Some(ends) = self.spiral_ends() {
                let mut t = doc.begin("Preview");
                let made = self.wind(&mut t, level, ends);
                self.preview = made.ok().and_then(|id| t.component_as_built(id));
            }
            return;
        }
        let next = self.next_run(doc, level).ok().flatten();
        let (Ok(rules), Ok(left)) = (
            doc.stair_rules(self.settings.type_id),
            self.remaining(doc, level, &self.runs),
        ) else {
            return;
        };
        let mut runs = self.runs.clone();
        runs.extend(next);
        if let Some(run) = next {
            let shown = if rules.is_ramp() {
                let after = (left - run.length()) / 1000.0;
                format!("{:.1} m, {after:.1} m to go", run.length() / 1000.0)
            } else {
                let risers = (run.length() / rules.tread).round() + 1.0;
                let after = self
                    .remaining(doc, level, &runs)
                    .unwrap_or_default()
                    .max(0.0);
                format!("{risers:.0} risers, {after:.0} to go")
            };
            self.readout = Some((run.end, shown));
        }
        if !runs.is_empty() {
            let mut t = doc.begin("Preview");
            let made = self.build(&mut t, level, runs);
            self.preview = made.ok().and_then(|id| t.component_as_built(id));
        }
    }

    /// Returns the stair once it reaches its top.
    pub fn click(
        &mut self,
        doc: &mut Document,
        level: ElementId,
        walls: &[PlanWall],
        pointer: Pointer,
    ) -> Result<Option<ElementId>> {
        if self.level.is_some_and(|l| l != level) {
            return Err(Error::InvalidValue(
                "this stair was started on another plan".into(),
            ));
        }
        self.pointer(doc, level, walls, pointer);
        self.override_next = None;
        self.level = Some(level);
        if self.from.is_none() {
            self.from = self.snap.map(|s| s.point);
            return Ok(None);
        }
        if let Some(ends) = self.spiral_ends().filter(|_| self.settings.spiral) {
            let made = doc.transact("Stair", |t| {
                let made = self.wind(t, level, ends)?;
                self.replace(t, made)
            })?;
            self.escape();
            return Ok(Some(made));
        }
        let Some(run) = self.next_run(doc, level)? else {
            return Ok(None);
        };
        self.runs.push(run);
        self.from = None;
        if self.remaining(doc, level, &self.runs)? < 1.5 {
            return self.finish(doc);
        }
        Ok(None)
    }

    /// The foot and the centre of a spiral, once there are both.
    fn spiral_ends(&self) -> Option<[Point2; 2]> {
        Some([self.snap?.point, self.from?])
    }

    fn wind(
        &self,
        t: &mut Transaction<'_>,
        level: ElementId,
        ends: [Point2; 2],
    ) -> Result<ElementId> {
        let settings = &self.settings;
        let (top, _) = self.top(t, level);
        let (kind, width) = (settings.type_id, settings.width);
        t.create_spiral_stair(kind, level, top, width, ends, settings.clockwise)
    }

    /// Makes the stair from the runs there are. Its risers are as tall as they
    /// need to be to reach the top.
    pub fn finish(&mut self, doc: &mut Document) -> Result<Option<ElementId>> {
        let Some(level) = self.level.filter(|_| !self.runs.is_empty()) else {
            return Ok(None);
        };
        let runs = std::mem::take(&mut self.runs);
        let name = match doc.stair_rules(self.settings.type_id)?.is_ramp() {
            true => "Ramp",
            false => "Stair",
        };
        let made = doc.transact(name, |t| {
            let made = self.build(t, level, runs)?;
            self.replace(t, made)
        });
        self.escape();
        made.map(Some)
    }

    /// Forgets what has been drawn. Returns false if there was nothing.
    pub fn escape(&mut self) -> bool {
        let busy = self.from.is_some() || !self.runs.is_empty();
        *self = Self {
            level: self.redraws.and(self.level),
            redraws: self.redraws,
            ..Self::new(self.settings)
        };
        busy
    }

    fn build(
        &self,
        t: &mut Transaction<'_>,
        level: ElementId,
        runs: Vec<Line2>,
    ) -> Result<ElementId> {
        let (settings, (top, _)) = (&self.settings, self.top(t, level));
        let made = t.create_stair(settings.type_id, level, top, settings.width, runs)?;
        if settings.winders {
            t.set_parameter(made, BuiltIn::HasWinders, Value::YesNo(true))?;
        }
        Ok(made)
    }
}

/// Draws a railing, a corner at a time.
#[derive(Debug, Default)]
pub struct RailingTool {
    /// Whether it goes up and down with what is under it, rather than keep to
    /// its level.
    pub follows: bool,
    /// What type it is made in, if not the first.
    pub type_id: Option<ElementId>,
    level: Option<ElementId>,
    path: Vec<Point2>,
    snap: Option<Snap>,
    override_next: Option<SnapOverride>,
}

impl RailingTool {
    pub fn prompt(&self) -> &'static str {
        match self.path.len() {
            0 => "Click the start of the railing.",
            1 => "Click the next corner.",
            _ => "Click the next corner, or press Enter to finish.",
        }
    }

    pub fn snap(&self) -> Option<Snap> {
        self.snap
    }

    /// The path so far, and on to the pointer.
    pub fn preview(&self) -> Vec<Line2> {
        let next = self.snap.map(|s| s.point).filter(|_| !self.path.is_empty());
        let points: Vec<_> = self.path.iter().copied().chain(next).collect();
        points.windows(2).map(|p| Line2::new(p[0], p[1])).collect()
    }

    pub fn override_snap(&mut self, mode: SnapOverride) {
        self.override_next = Some(mode);
    }

    pub fn pointer(
        &mut self,
        doc: &Document,
        level: ElementId,
        walls: &[PlanWall],
        pointer: Pointer,
    ) {
        if self.level.is_none_or(|l| l == level) {
            let from = self.path.last().copied();
            self.snap = Some(find_snap(
                doc,
                level,
                walls,
                pointer,
                from,
                self.override_next,
            ));
        }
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
        self.level = Some(self.level.unwrap_or(level));
        if let Some(snap) = self.snap {
            let last = self.path.last();
            // Clicking the last corner again finishes too.
            if last.is_some_and(|p| vec(*p).distance(vec(snap.point)) < 1.0) {
                return self.finish(doc);
            }
            self.path.push(snap.point);
        }
        Ok(None)
    }

    pub fn finish(&mut self, doc: &mut Document) -> Result<Option<ElementId>> {
        let Some(level) = self.level.filter(|_| self.path.len() > 1) else {
            return Ok(None);
        };
        let path = std::mem::take(&mut self.path);
        self.escape();
        let host = self.follows.then(|| doc.railing_hosts(&path, level));
        let host = host.and_then(|hosts| hosts.first().copied());
        let type_id = self.type_id;
        doc.transact("Railing", |t| {
            let made = t.create_railing(level, path)?;
            if let Some(kind) = type_id {
                t.change_type(made, kind)?;
            }
            t.host_railing(made, host)?;
            Ok(made)
        })
        .map(Some)
    }

    /// Forgets what has been drawn. Returns false if there was nothing.
    pub fn escape(&mut self) -> bool {
        let busy = !self.path.is_empty();
        *self = Self {
            follows: self.follows,
            type_id: self.type_id,
            ..Self::default()
        };
        busy
    }
}
