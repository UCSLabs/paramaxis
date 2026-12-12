//! Draws ground and property lines, measures heights, and finds ways through.

use paramaxis_core::{BuildingModel, Category, Document, ElementId, Error, Line2, Point2, Result};

use crate::plan::PlanWall;
use crate::snap::{Snap, SnapOverride};
use crate::stair_tool::find_snap;
use crate::wall_tool::Pointer;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SiteKind {
    Ground,
    /// The height of some ground at a place.
    Spot,
    /// A plain block to make a building from.
    Mass,
    Property,
    /// The shortest walk between two places.
    Travel,
}

impl SiteKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Ground => "Ground",
            Self::Spot => "Spot height",
            Self::Mass => "Mass",
            Self::Property => "Property line",
            Self::Travel => "Path of travel",
        }
    }

    pub fn category(self) -> Category {
        match self {
            Self::Ground | Self::Spot => Category::Topography,
            Self::Mass => Category::Mass,
            Self::Property => Category::PropertyLines,
            Self::Travel => Category::PathsOfTravel,
        }
    }

    /// Whether what it makes goes by a height that the user sets.
    pub fn has_height(self) -> bool {
        matches!(self, Self::Ground | Self::Spot | Self::Mass)
    }
}

#[derive(Debug)]
pub struct SiteTool {
    pub kind: SiteKind,
    /// Above the level, for ground and heights, or of a mass.
    pub height: f64,
    level: Option<ElementId>,
    points: Vec<Point2>,
    snap: Option<Snap>,
    override_next: Option<SnapOverride>,
}

impl SiteTool {
    pub fn new(kind: SiteKind) -> Self {
        Self {
            kind,
            // Just under the floors of a building on the same level.
            height: match kind {
                SiteKind::Ground => -150.0,
                SiteKind::Mass => 9000.0,
                _ => 0.0,
            },
            level: None,
            points: vec![],
            snap: None,
            override_next: None,
        }
    }

    pub fn prompt(&self) -> &'static str {
        match (self.kind, self.points.len()) {
            (SiteKind::Spot, _) => "Set the height in Properties, then click on the ground.",
            (SiteKind::Travel, 0) => "Click where the walk starts.",
            (SiteKind::Travel, _) => "Click where it leads.",
            (_, 0) => "Click the first corner.",
            (_, 1 | 2) => "Click the next corner.",
            _ => "Click the next corner, or press Enter to close it.",
        }
    }

    pub fn snap(&self) -> Option<Snap> {
        self.snap
    }

    /// The corners so far, and on to the pointer and back.
    pub fn preview(&self) -> Vec<Line2> {
        let next = self
            .snap
            .map(|s| s.point)
            .filter(|_| !self.points.is_empty());
        let mut points: Vec<_> = self.points.iter().copied().chain(next).collect();
        if self.kind != SiteKind::Travel && points.len() > 2 {
            points.push(points[0]);
        }
        let lines = points.windows(2).map(|p| Line2::new(p[0], p[1]));
        lines.filter(|l| l.length() >= 1.0).collect()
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
            let from = self.points.last().copied();
            let mode = self.override_next;
            self.snap = Some(find_snap(doc, level, walls, pointer, from, mode));
        }
    }

    /// `model` is the building that a path goes through.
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
        if self.kind == SiteKind::Spot {
            let ground = doc.ground_under(at).ok_or(Error::InvalidValue(
                "there is no ground there; draw some first".into(),
            ))?;
            let (wanted, base) = (self.height, doc.elevation(level)?);
            doc.transact("Spot Height", |t| t.set_spot(ground, at, base + wanted))?;
            return Ok(Some(ground));
        }
        if self.kind == SiteKind::Travel
            && let Some(from) = self.points.first().copied()
        {
            let model = BuildingModel::new(doc);
            let way = doc.way_between(&model, level, [from, at]);
            self.escape();
            let way = way.ok_or(Error::InvalidValue("there is no way through".into()))?;
            let made = doc.transact("Path of Travel", |t| t.create_travel(level, way));
            return made.map(Some);
        }
        self.level = Some(level);
        let near = |p: &Point2| Line2::new(*p, at).length() <= pointer.reach;
        if self.points.len() > 2 && self.points.first().is_some_and(near) {
            return self.finish(doc);
        }
        if !self
            .points
            .last()
            .is_some_and(|p| Line2::new(*p, at).length() < 1.0)
        {
            self.points.push(at);
        }
        Ok(None)
    }

    /// Closes the shape.
    pub fn finish(&mut self, doc: &mut Document) -> Result<Option<ElementId>> {
        let closed = !matches!(self.kind, SiteKind::Spot | SiteKind::Travel);
        let Some(level) = self.level.filter(|_| closed && self.points.len() > 2) else {
            return Ok(None);
        };
        let outline = std::mem::take(&mut self.points);
        self.escape();
        let made = doc.transact(self.kind.name(), |t| match self.kind {
            SiteKind::Property => t.create_property_line(level, outline),
            SiteKind::Mass => t.create_mass(level, outline, self.height),
            _ => {
                let spots = outline.iter().map(|p| (*p, self.height)).collect();
                t.create_terrain(level, outline, spots)
            }
        });
        made.map(Some)
    }

    /// Forgets what has been drawn. Returns false if there was nothing.
    pub fn escape(&mut self) -> bool {
        let busy = !self.points.is_empty();
        self.points.clear();
        (self.level, self.snap) = (None, None);
        busy
    }
}
