//! The door and window tools.

use paramaxis_core::{
    BuiltIn, Category, Document, ElementId, OpeningPlacement, Point2, Result, Value, WallShape,
};

use crate::geometry::{direction, vec};
use crate::plan::{PlanWall, pick_wall};
use crate::snap::length_increment;
use crate::wall_tool::Pointer;

#[derive(Debug, Clone, PartialEq)]
pub struct OpeningSettings {
    pub type_id: ElementId,
    /// Height above the level.
    pub sill: f64,
}

/// Sets doors or windows into walls, one click each.
#[derive(Debug)]
pub struct OpeningTool {
    pub category: Category,
    pub settings: OpeningSettings,
    hinge_far: bool,
    placement: Option<OpeningPlacement>,
    preview: Option<WallShape>,
}

impl OpeningTool {
    pub fn new(category: Category, settings: OpeningSettings) -> Self {
        Self {
            category,
            settings,
            hinge_far: false,
            placement: None,
            preview: None,
        }
    }

    pub fn prompt(&self) -> &'static str {
        match self.category {
            Category::Doors => {
                "Click a wall to place a door. Point to the side it opens to, and press Space to change its hinge."
            }
            _ => "Click a wall to place a window.",
        }
    }

    /// The wall as it would be, with the new opening last.
    pub fn preview(&self) -> Option<&WallShape> {
        self.preview.as_ref()
    }

    /// Distances from the ends of the wall to the edges of the opening.
    pub fn clearances(&self) -> Option<[(Point2, f64); 2]> {
        let shape = self.preview.as_ref()?;
        let opening = shape.openings().last()?;
        let line = shape.geometry.location_line;
        let length = line.length();
        Some([
            (line.at(opening.from / 2.0), opening.from),
            (line.at((opening.to + length) / 2.0), length - opening.to),
        ])
    }

    pub fn flip(&mut self) {
        self.hinge_far = !self.hinge_far;
    }

    pub fn pointer(
        &mut self,
        doc: &mut Document,
        level: ElementId,
        walls: &[PlanWall],
        pointer: Pointer,
    ) {
        self.placement = self.plan(doc, level, walls, pointer);
        self.preview = None;
        if let Some(placement) = &self.placement {
            let mut t = doc.begin("Preview");
            if t.place_opening(placement).is_ok() {
                self.preview = t.wall_shape(placement.host).ok();
            }
        }
    }

    /// Where a click would put it, kept within the wall and on round numbers.
    fn plan(
        &self,
        doc: &Document,
        level: ElementId,
        walls: &[PlanWall],
        pointer: Pointer,
    ) -> Option<OpeningPlacement> {
        let host = pick_wall(walls, pointer.at, pointer.reach * 1.5)?;
        let wall = walls.iter().find(|w| w.id == host)?;
        let width = doc.parameter(self.settings.type_id, BuiltIn::Width).ok()?;
        let Some(Value::Length(width)) = width.value else {
            return None;
        };
        let line = wall.location_line;
        let (length, half) = (line.length(), width / 2.0);
        if length < width {
            return None;
        }
        let at = line.distance_along(pointer.at);
        let middle = length / 2.0;
        let along = if (at - middle).abs() <= pointer.reach / 2.0 {
            middle
        } else {
            // Round the gap to whichever end is nearer, as that is the one people set out from.
            let step = length_increment(pointer.reach);
            let round = |v: f64| (v / step).round() * step;
            if at < middle {
                round(at - half) + half
            } else {
                length - (round(length - at - half) + half)
            }
        };
        // Openings swing towards the side the pointer is on.
        let exterior = vec(wall.faces[0].start) - vec(wall.faces[1].start);
        let side = vec(pointer.at) - vec(line.start);
        let across = direction(line).perp();
        let opens_out = side.dot(across) * exterior.dot(across) > 0.0;
        Some(OpeningPlacement {
            type_id: self.settings.type_id,
            host,
            level,
            along: along.clamp(half, length - half),
            sill: self.settings.sill,
            opens_out,
            hinge_far: self.hinge_far,
        })
    }

    /// Places the opening. `None` if there is no wall to put it in.
    pub fn click(
        &mut self,
        doc: &mut Document,
        level: ElementId,
        walls: &[PlanWall],
        pointer: Pointer,
    ) -> Result<Option<ElementId>> {
        self.pointer(doc, level, walls, pointer);
        let Some(placement) = self.placement.take() else {
            return Ok(None);
        };
        self.preview = None;
        let name = match self.category {
            Category::Doors => "Door",
            _ => "Window",
        };
        doc.transact(name, |t| t.place_opening(&placement))
            .map(Some)
    }
}
