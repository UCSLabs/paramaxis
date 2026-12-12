//! Draws ducts, pipes, trays and conduits, a length at a time.

use paramaxis_core::{
    ComponentShape, Document, ElementId, Error, Line2, Point2, Result, RunKind, Transaction,
};

use crate::plan::PlanWall;
use crate::snap::{Snap, SnapOverride};
use crate::stair_tool::find_snap;
use crate::wall_tool::Pointer;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RunSettings {
    pub type_id: ElementId,
    pub system: ElementId,
    /// The same twice if it is round.
    pub size: [f64; 2],
    /// Height of the middle above the level. Changing it on the way makes a riser.
    pub offset: f64,
    /// How much it rises along its length, in hundredths.
    pub slope: f64,
}

#[derive(Debug)]
pub struct RunTool {
    pub kind: RunKind,
    pub settings: RunSettings,
    level: Option<ElementId>,
    /// Where the next length starts, and how high.
    from: Option<(Point2, f64)>,
    snap: Option<Snap>,
    override_next: Option<SnapOverride>,
    preview: Vec<ComponentShape>,
    readout: Option<(Point2, String)>,
}

type Length = [(Point2, f64); 2];

impl RunTool {
    pub fn new(kind: RunKind, settings: RunSettings) -> Self {
        Self {
            kind,
            settings,
            level: None,
            from: None,
            snap: None,
            override_next: None,
            preview: vec![],
            readout: None,
        }
    }

    pub fn prompt(&self) -> &'static str {
        match self.from {
            None => "Click where it starts. On another run, it starts at the same height.",
            Some(_) => "Click where it goes next. Change the offset to go up or down. Esc ends it.",
        }
    }

    pub fn preview(&self) -> &[ComponentShape] {
        &self.preview
    }

    pub fn snap(&self) -> Option<Snap> {
        self.snap
    }

    pub fn readout(&self) -> Option<&(Point2, String)> {
        self.readout.as_ref()
    }

    pub fn override_snap(&mut self, mode: SnapOverride) {
        self.override_next = Some(mode);
    }

    pub fn escape(&mut self) -> bool {
        let busy = self.from.is_some();
        (self.from, self.level, self.readout) = (None, None, None);
        self.preview.clear();
        busy
    }

    /// The lengths that a click would add, with a riser wherever heights differ.
    fn lengths(&self, doc: &Document, level: ElementId) -> Vec<Length> {
        let (Some((from, was)), Some(at)) = (self.from, self.snap.map(|s| s.point)) else {
            return vec![];
        };
        let start = self.settings.offset;
        let along = Line2::new(from, at).length();
        if along < 1.0 {
            return vec![];
        }
        let end = start + along * self.settings.slope / 100.0;
        let mut lengths = vec![];
        if (was - start).abs() >= 1.0 {
            lengths.push([(from, was), (from, start)]);
        }
        lengths.push([(from, start), (at, end)]);
        // Up or down to meet whatever is there.
        let there = doc.run_height_at(level, at, self.kind, self.settings.system);
        if let Some(there) = there.filter(|z| (z - end).abs() >= 1.0) {
            lengths.push([(at, end), (at, there)]);
        }
        lengths
    }

    fn build(
        &self,
        t: &mut Transaction<'_>,
        level: ElementId,
        lengths: &[Length],
    ) -> Result<Vec<ElementId>> {
        let RunSettings {
            type_id,
            system,
            size,
            ..
        } = self.settings;
        let lengths = lengths.iter();
        lengths
            .map(|ends| t.create_run(type_id, level, system, *ends, size))
            .collect()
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
        let from = self.from.map(|(p, _)| p);
        self.snap = Some(find_snap(
            doc,
            level,
            walls,
            pointer,
            from,
            self.override_next,
        ));
        self.readout = from.zip(self.snap).map(|(from, to)| {
            let length = Line2::new(from, to.point).length();
            (to.point, format!("{length:.0}"))
        });
        let lengths = self.lengths(doc, level);
        let mut t = doc.begin("Preview");
        let made = self.build(&mut t, level, &lengths).unwrap_or_default();
        let shapes = made.into_iter().filter_map(|id| t.component_as_built(id));
        self.preview = shapes.collect();
    }

    pub fn click(
        &mut self,
        doc: &mut Document,
        level: ElementId,
        walls: &[PlanWall],
        pointer: Pointer,
    ) -> Result<Option<ElementId>> {
        if self.level.is_some_and(|l| l != level) {
            return Err(Error::InvalidValue(
                "this was started on another plan".into(),
            ));
        }
        self.pointer(doc, level, walls, pointer);
        self.override_next = None;
        let Some(at) = self.snap.map(|s| s.point) else {
            return Ok(None);
        };
        self.level = Some(level);
        if self.from.is_none() {
            let there = doc.run_height_at(level, at, self.kind, self.settings.system);
            self.settings.offset = there.unwrap_or(self.settings.offset);
            self.from = Some((at, self.settings.offset));
            return Ok(None);
        }
        let lengths = self.lengths(doc, level);
        let Some([_, (end, height)]) = lengths.last().copied() else {
            return Ok(None);
        };
        let made = doc.transact("Run", |t| self.build(t, level, &lengths))?;
        self.from = Some((end, height));
        self.settings.offset = height;
        self.preview.clear();
        Ok(made.last().copied())
    }
}
