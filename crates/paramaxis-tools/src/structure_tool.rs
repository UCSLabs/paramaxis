//! Places beams, braces, trusses, structural columns, footings and beam systems.

use std::f64::consts::{FRAC_PI_2, PI};

use paramaxis_core::{
    Category, ComponentShape, Document, ElementId, Line2, Point2, Result, TopConstraint,
    Transaction,
};

use crate::plan::PlanWall;
use crate::snap::{Snap, SnapOverride};
use crate::stair_tool::{find_snap, top_of};
use crate::wall_tool::Pointer;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StructureKind {
    Beam,
    Brace,
    Truss,
    Column,
    Footing,
    /// Fills a bay with beams.
    System,
    /// These go along the edges of roofs, and the last along those of floors.
    Fascia,
    Gutter,
    SlabEdge,
    /// These go along the faces of walls, in elevations and sections.
    Sweep,
    Reveal,
}

impl StructureKind {
    pub const ALL: [Self; 11] = [
        Self::Beam,
        Self::Brace,
        Self::Column,
        Self::Truss,
        Self::System,
        Self::Footing,
        Self::Fascia,
        Self::Gutter,
        Self::SlabEdge,
        Self::Sweep,
        Self::Reveal,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Beam => "Beam",
            Self::Brace => "Brace",
            Self::Truss => "Truss",
            Self::Column => "Structural column",
            Self::Footing => "Footing",
            Self::System => "Beam system",
            Self::Fascia => "Fascia",
            Self::Gutter => "Gutter",
            Self::SlabEdge => "Slab edge",
            Self::Sweep => "Wall sweep",
            Self::Reveal => "Reveal",
        }
    }

    pub fn category(self) -> Category {
        match self {
            Self::Beam | Self::Brace => Category::StructuralFraming,
            Self::Truss => Category::Trusses,
            Self::Column => Category::StructuralColumns,
            Self::Footing => Category::Foundations,
            Self::System => Category::BeamSystems,
            Self::Fascia => Category::Fascias,
            Self::Gutter => Category::Gutters,
            Self::SlabEdge => Category::SlabEdges,
            Self::Sweep => Category::WallSweeps,
            Self::Reveal => Category::WallReveals,
        }
    }

    /// Whether it is drawn from one point to another.
    fn is_line(self) -> bool {
        matches!(self, Self::Beam | Self::Brace | Self::Truss)
    }

    /// Whether it goes along the edge of something.
    pub fn is_edge(self) -> bool {
        matches!(self, Self::Fascia | Self::Gutter | Self::SlabEdge)
    }

    /// Whether it goes along the face of a wall, and so is placed from the side.
    pub fn is_trim(self) -> bool {
        matches!(self, Self::Sweep | Self::Reveal)
    }

    /// Types that the tool can place.
    pub fn types(self, doc: &Document) -> Vec<ElementId> {
        let mut types = doc.types_in(self.category());
        if self == Self::Footing {
            let is_pad = |t: &ElementId| {
                matches!(
                    doc.structural_type(*t),
                    Some(paramaxis_core::StructuralType::Pad { .. })
                )
            };
            types.retain(is_pad);
        }
        types
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StructureSettings {
    pub type_id: ElementId,
    /// Height above the level. For a brace, that of its start.
    pub offset: f64,
    /// For columns, and for the end of a brace.
    pub to_next_level: bool,
    pub height: f64,
    /// The furthest apart that the beams of a system may be.
    pub spacing: f64,
    /// Anticlockwise, in radians. For a system, the way its beams run.
    pub rotation: f64,
    /// Start each beam where the last one ended.
    pub chain: bool,
}

impl StructureSettings {
    pub fn new(type_id: ElementId) -> Self {
        Self {
            type_id,
            offset: 0.0,
            to_next_level: true,
            height: 3000.0,
            spacing: 400.0,
            rotation: 0.0,
            chain: false,
        }
    }
}

#[derive(Debug)]
pub struct StructureTool {
    pub kind: StructureKind,
    pub settings: StructureSettings,
    level: Option<ElementId>,
    /// How far off an edge can be picked from.
    reach: f64,
    from: Option<Point2>,
    snap: Option<Snap>,
    override_next: Option<SnapOverride>,
    preview: Option<ComponentShape>,
    readout: Option<(Point2, String)>,
}

impl StructureTool {
    pub fn new(kind: StructureKind, settings: StructureSettings) -> Self {
        Self {
            kind,
            settings,
            level: None,
            reach: 0.0,
            from: None,
            snap: None,
            override_next: None,
            preview: None,
            readout: None,
        }
    }

    pub fn prompt(&self) -> &'static str {
        match (self.kind, self.from) {
            (StructureKind::Column | StructureKind::Footing, _) => {
                "Click to place it. Space turns it."
            }
            (StructureKind::System, _) => {
                "Click inside a bay with beams or walls all round. Space turns the beams."
            }
            (StructureKind::Sweep | StructureKind::Reveal, _) => {
                "Click a wall in an elevation or section, at the height of the lower edge."
            }
            (StructureKind::SlabEdge, _) => {
                "Click an edge of a floor on this level, or again to take it off."
            }
            (StructureKind::Fascia | StructureKind::Gutter, _) => {
                "Click an edge of a roof on this level, or again to take it off."
            }
            (_, None) => "Click where it starts.",
            (_, Some(_)) => "Click where it ends.",
        }
    }

    pub fn preview(&self) -> Option<&ComponentShape> {
        self.preview.as_ref()
    }

    pub fn snap(&self) -> Option<Snap> {
        let picks = self.kind == StructureKind::System || self.kind.is_edge();
        self.snap.filter(|_| !picks)
    }

    /// How long it is, and where to say so.
    pub fn readout(&self) -> Option<&(Point2, String)> {
        self.readout.as_ref()
    }

    /// A quarter turn.
    pub fn turn(&mut self) {
        self.settings.rotation = (self.settings.rotation + FRAC_PI_2) % PI;
    }

    pub fn override_snap(&mut self, mode: SnapOverride) {
        self.override_next = Some(mode);
    }

    pub fn escape(&mut self) -> bool {
        let busy = self.from.is_some();
        (self.from, self.preview, self.readout, self.level) = (None, None, None, None);
        busy
    }

    pub fn pointer(
        &mut self,
        doc: &mut Document,
        level: ElementId,
        walls: &[PlanWall],
        pointer: Pointer,
    ) {
        if self.level.is_some_and(|l| l != level) || self.kind.is_trim() {
            return;
        }
        let mode = match self.kind {
            StructureKind::System => Some(SnapOverride::Off),
            kind if kind.is_edge() => Some(SnapOverride::Off),
            _ => self.override_next,
        };
        self.snap = Some(find_snap(doc, level, walls, pointer, self.from, mode));
        self.readout = self.from.zip(self.snap).map(|(from, to)| {
            let length = Line2::new(from, to.point).length();
            (to.point, format!("{length:.0}"))
        });
        self.reach = pointer.reach;
        let mut t = doc.begin("Preview");
        let made = self.build(&mut t, level);
        self.preview = made.ok().flatten().and_then(|id| t.component_as_built(id));
    }

    /// Shows one on a wall's exterior or interior, seen from the side, with its
    /// underside at an elevation. Close to the top or the foot it goes right to it.
    pub fn side_pointer(
        &mut self,
        doc: &mut Document,
        on: Option<(ElementId, bool)>,
        z: f64,
        reach: f64,
    ) {
        self.reach = reach;
        self.preview = on.and_then(|on| {
            let mut t = doc.begin("Preview");
            let made = self.trim(&mut t, on, z).ok()?;
            t.component_as_built(made)
        });
    }

    pub fn side_click(
        &mut self,
        doc: &mut Document,
        on: Option<(ElementId, bool)>,
        z: f64,
        reach: f64,
    ) -> Result<Option<ElementId>> {
        let Some(on) = on else {
            return Ok(None);
        };
        self.reach = reach;
        self.preview = None;
        let name = format!("Add {}", self.kind.name());
        doc.transact(&name, |t| self.trim(t, on, z)).map(Some)
    }

    fn trim(
        &self,
        t: &mut Transaction<'_>,
        (wall, interior): (ElementId, bool),
        z: f64,
    ) -> Result<ElementId> {
        use paramaxis_core::{BuiltIn, Value};
        let shape = t.wall_shape(wall)?;
        let tall = t.parameter(self.settings.type_id, BuiltIn::Height)?;
        let tall = match tall.value {
            Some(Value::Length(v)) => v,
            _ => 0.0,
        };
        let base = shape.geometry.base_elevation;
        let full = shape.highest() - base;
        let up = z - base;
        let up = match () {
            () if up.abs() <= self.reach => 0.0,
            () if up + tall >= full - self.reach => (full - tall).max(0.0),
            () => up.max(0.0).round(),
        };
        t.create_wall_trim(self.settings.type_id, wall, interior, up)
    }

    fn build(&self, t: &mut Transaction<'_>, level: ElementId) -> Result<Option<ElementId>> {
        let Some(at) = self.snap.map(|s| s.point) else {
            return Ok(None);
        };
        let s = self.settings;
        let top = || top_of(t, level, s.to_next_level, s.height);
        let line = self.from.map(|from| Line2::new(from, at));
        if self.kind.is_line() && line.is_none_or(|l| l.length() < 1.0) {
            return Ok(None);
        }
        if self.kind.is_edge() {
            return self.follow(t, level, at);
        }
        let made = match (self.kind, line) {
            (StructureKind::Beam, Some(line)) => {
                t.create_beam(s.type_id, level, line, [s.offset; 2])?
            }
            (StructureKind::Brace, Some(line)) => {
                let (_, up) = top();
                t.create_beam(s.type_id, level, line, [s.offset, up])?
            }
            (StructureKind::Truss, Some(line)) => {
                let made = t.create_truss(s.type_id, level, line)?;
                self.raise(t, made)?;
                made
            }
            (StructureKind::Column, _) => {
                let (top, _): (TopConstraint, f64) = top();
                t.create_post(s.type_id, level, top, at, s.rotation)?
            }
            (StructureKind::Footing, _) => {
                let made = t.create_pad(s.type_id, level, at)?;
                let turned = paramaxis_core::Value::Angle(s.rotation);
                t.set_parameter(made, paramaxis_core::BuiltIn::Rotation, turned)?;
                self.raise(t, made)?;
                made
            }
            (StructureKind::System, _) => {
                let made = t.create_beam_system(s.type_id, level, at, s.rotation, s.spacing)?;
                self.raise(t, made)?;
                made
            }
            _ => return Ok(None),
        };
        Ok(Some(made))
    }

    /// Runs it along the edge at a point as well, or takes it off there if that
    /// has one. There is one for each type on each roof or floor.
    fn follow(
        &self,
        t: &mut Transaction<'_>,
        level: ElementId,
        at: Point2,
    ) -> Result<Option<ElementId>> {
        let (kind, category) = (self.settings.type_id, self.kind.category());
        let Some((host, edge)) = t.edge_near(category, level, at, self.reach) else {
            return Ok(None);
        };
        let there = t.edgings_on(host, category);
        let edges_of = |t: &Transaction<'_>, id| t.edges_followed(id).map(|(_, e)| e.clone());
        for id in &there {
            let mut edges = edges_of(t, *id)?;
            if edges.remove(&edge) {
                match edges.is_empty() {
                    true => drop(t.delete(*id)?),
                    false => t.set_edges_followed(*id, &edges)?,
                }
                return Ok(Some(*id));
            }
        }
        for id in &there {
            if t.type_of(*id)? == kind {
                let mut edges = edges_of(t, *id)?;
                edges.insert(edge);
                t.set_edges_followed(*id, &edges)?;
                return Ok(Some(*id));
            }
        }
        let made = t.create_edging(kind, host, &[edge].into())?;
        let offset = paramaxis_core::Value::Length(self.settings.offset);
        t.set_parameter(made, paramaxis_core::BuiltIn::UpOffset, offset)?;
        Ok(Some(made))
    }

    /// Moves something to its height above the level.
    fn raise(&self, t: &mut Transaction<'_>, id: ElementId) -> Result<()> {
        let offset = paramaxis_core::Value::Length(self.settings.offset);
        t.set_parameter(id, paramaxis_core::BuiltIn::HeightOffset, offset)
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
        let at = self.snap.map(|s| s.point);
        if self.kind.is_line() && self.from.is_none() {
            self.level = Some(level);
            self.from = at;
            return Ok(None);
        }
        let made = doc.transact(self.kind.name(), |t| self.build(t, level))?;
        if made.is_some() {
            self.escape();
            if self.kind.is_line() && self.settings.chain {
                self.level = Some(level);
                self.from = at;
            }
        }
        Ok(made)
    }
}
