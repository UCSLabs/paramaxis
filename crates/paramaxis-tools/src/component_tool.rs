//! Places furniture, columns and the like, one click each.

use std::f64::consts::{FRAC_PI_2, TAU};

use paramaxis_core::{ComponentShape, Document, ElementId, Result, Transaction};

use crate::plan::PlanWall;
use crate::snap::{Request, Snap, SnapOverride, snap};
use crate::wall_tool::Pointer;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ComponentSettings {
    pub type_id: ElementId,
    /// Height above the level.
    pub offset: f64,
    /// Anticlockwise, in radians.
    pub rotation: f64,
}

#[derive(Debug)]
pub struct ComponentTool {
    pub settings: ComponentSettings,
    snap: Option<Snap>,
    override_next: Option<SnapOverride>,
    preview: Option<ComponentShape>,
}

impl ComponentTool {
    pub fn new(settings: ComponentSettings) -> Self {
        Self {
            settings,
            snap: None,
            override_next: None,
            preview: None,
        }
    }

    pub fn prompt(&self) -> &'static str {
        "Click to place it. Space turns it."
    }

    pub fn preview(&self) -> Option<&ComponentShape> {
        self.preview.as_ref()
    }

    pub fn snap(&self) -> Option<Snap> {
        self.snap
    }

    /// A quarter turn.
    pub fn turn(&mut self) {
        self.settings.rotation = (self.settings.rotation + FRAC_PI_2) % TAU;
    }

    pub fn override_snap(&mut self, mode: SnapOverride) {
        self.override_next = Some(mode);
    }

    pub fn pointer(
        &mut self,
        doc: &mut Document,
        level: ElementId,
        walls: &[PlanWall],
        pointer: Pointer,
    ) {
        let grids: Vec<_> = doc.grids().into_iter().map(|(_, line)| line).collect();
        self.snap = Some(snap(
            walls,
            &Request {
                at: pointer.at,
                from: None,
                tolerance: pointer.reach,
                orthogonal: false,
                rectangle: false,
                mode: self.override_next,
                points: &[],
                lines: &grids,
            },
        ));
        let mut t = doc.begin("Preview");
        let placed = self.place(&mut t, level);
        self.preview = placed.ok().and_then(|id| t.component_as_built(id?));
    }

    fn place(&self, t: &mut Transaction<'_>, level: ElementId) -> Result<Option<ElementId>> {
        let Some(snap) = self.snap else {
            return Ok(None);
        };
        let ComponentSettings {
            type_id,
            offset,
            rotation,
        } = self.settings;
        let id = t.place_component(type_id, level, offset, snap.point)?;
        t.set_rotation(id, rotation)?;
        Ok(Some(id))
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
        doc.transact("Component", |t| self.place(t, level))
    }
}
