//! Puts cameras in a plan, or draws the way for one to go.

use paramaxis_core::{Document, ElementId, Point2, Result};

use crate::plan::PlanWall;
use crate::snap::{Snap, SnapOverride};
use crate::stair_tool::find_snap;
use crate::wall_tool::Pointer;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EyeKind {
    /// Where to stand, then what to look at.
    Camera,
    /// Places to go through.
    Walk,
    /// Where an elevation looks from, which is towards the nearest wall.
    Elevation,
}

/// Places closer together than this are one.
const LEAST: f64 = 1.0;

#[derive(Debug)]
pub struct EyeTool {
    pub kind: EyeKind,
    level: Option<ElementId>,
    points: Vec<Point2>,
    snap: Option<Snap>,
    override_next: Option<SnapOverride>,
    /// The nearest place on a wall, for an elevation to face.
    facing: Option<Point2>,
}

impl EyeTool {
    pub fn new(kind: EyeKind) -> Self {
        Self {
            kind,
            level: None,
            points: vec![],
            snap: None,
            override_next: None,
            facing: None,
        }
    }

    pub fn prompt(&self) -> &'static str {
        match (self.kind, self.points.len()) {
            (EyeKind::Camera, 0) => "Click where to stand.",
            (EyeKind::Camera, _) => "Click what to look at.",
            (EyeKind::Elevation, _) => {
                "Click where to look from. It faces the nearest wall, and Properties has the \
                 other three ways."
            }
            (EyeKind::Walk, 0) => "Click where the walk starts.",
            (EyeKind::Walk, 1) => "Click the next place to walk to.",
            (EyeKind::Walk, _) => "Click the next place to walk to, or press Enter to finish.",
        }
    }

    pub fn snap(&self) -> Option<Snap> {
        self.snap
    }

    pub fn override_snap(&mut self, mode: SnapOverride) {
        self.override_next = Some(mode);
    }

    /// The places so far, and the one that a click would add.
    pub fn preview(&self) -> Vec<Point2> {
        let next = self.snap.map(|s| s.point);
        let facing = next.and(self.facing);
        self.points
            .iter()
            .copied()
            .chain(next)
            .chain(facing)
            .collect()
    }

    pub fn pointer(
        &mut self,
        doc: &Document,
        level: ElementId,
        walls: &[PlanWall],
        pointer: Pointer,
    ) {
        let from = self.points.last().copied();
        let snap = find_snap(doc, level, walls, pointer, from, self.override_next);
        self.snap = Some(snap);
        let at = snap.point;
        let sides = walls.iter().flat_map(|w| w.edges().collect::<Vec<_>>());
        let near = sides.map(|side| side.nearest(at));
        let near = near.map(|p| ((p.x - at.x).hypot(p.y - at.y), p));
        let near = near.filter(|(gap, _)| self.kind == EyeKind::Elevation && *gap >= LEAST);
        self.facing = near.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, p)| p);
    }

    /// Returns the new view once there is enough to make one of.
    pub fn click(
        &mut self,
        doc: &mut Document,
        level: ElementId,
        walls: &[PlanWall],
        pointer: Pointer,
    ) -> Result<Option<ElementId>> {
        self.pointer(doc, level, walls, pointer);
        self.override_next = None;
        let Some(at) = self.snap.map(|s| s.point) else {
            return Ok(None);
        };
        if self.kind == EyeKind::Elevation {
            let facing = self.facing;
            let made = doc.transact("Elevation", |t| t.create_elevation(level, at, facing))?;
            return Ok(Some(made));
        }
        // It is all on the level of the plan that it was begun in.
        let level = *self.level.get_or_insert(level);
        let last = self.points.last();
        if last.is_some_and(|p| (p.x - at.x).hypot(p.y - at.y) < LEAST) {
            return Ok(None);
        }
        if let (EyeKind::Camera, Some(from)) = (self.kind, last.copied()) {
            let made = doc.transact("Camera", |t| t.create_camera(level, from, at))?;
            self.escape();
            return Ok(Some(made));
        }
        self.points.push(at);
        Ok(None)
    }

    /// Ends a walk where it has got to.
    pub fn finish(&mut self, doc: &mut Document) -> Result<Option<ElementId>> {
        let (Some(level), EyeKind::Walk, 2..) = (self.level, self.kind, self.points.len()) else {
            return Ok(None);
        };
        let points = std::mem::take(&mut self.points);
        self.escape();
        let made = doc.transact("Walkthrough", |t| t.create_walk(level, &points))?;
        Ok(Some(made))
    }

    /// Forgets the places so far. Returns false if there were none.
    pub fn escape(&mut self) -> bool {
        let was_drawing = !self.points.is_empty();
        *self = Self::new(self.kind);
        was_drawing
    }
}
