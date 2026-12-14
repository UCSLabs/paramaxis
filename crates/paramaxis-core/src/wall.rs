//! Straight walls: layered structure, vertical constraints and location line.

use serde::{Deserialize, Serialize};

use crate::geometry::{Line2, MIN_SIZE};
use crate::{ElementId, Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LayerFunction {
    Structure,
    Substrate,
    ThermalAir,
    Finish,
    /// Zero-thickness barrier.
    Membrane,
}

impl LayerFunction {
    pub const ALL: [Self; 5] = [
        Self::Structure,
        Self::Substrate,
        Self::ThermalAir,
        Self::Finish,
        Self::Membrane,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Structure => "Structure",
            Self::Substrate => "Substrate",
            Self::ThermalAir => "Thermal/Air",
            Self::Finish => "Finish",
            Self::Membrane => "Membrane",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub function: LayerFunction,
    pub thickness: f64,
    pub material: Option<ElementId>,
    /// Whether it turns the corner where the layers of its wall do. `None` is
    /// as usual for what it is for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wraps: Option<bool>,
}

impl Layer {
    /// Whether it turns the corner at openings and ends. Finishes do, and what
    /// they are fixed to, unless it was said that they do not.
    pub fn wraps(&self) -> bool {
        let usual = matches!(
            self.function,
            LayerFunction::Finish | LayerFunction::Substrate
        );
        self.wraps.unwrap_or(usual) && self.thickness > 0.0
    }

    pub fn new(function: LayerFunction, thickness: f64) -> Self {
        Self {
            function,
            thickness,
            material: None,
            wraps: None,
        }
    }
}

/// Which layers outside the core go round it, at an opening or an end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Wrap {
    #[default]
    None,
    Exterior,
    Interior,
    /// They meet in the middle of the core.
    Both,
}

impl Wrap {
    pub const ALL: [Self; 4] = [Self::None, Self::Exterior, Self::Interior, Self::Both];

    pub fn name(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Exterior => "Exterior",
            Self::Interior => "Interior",
            Self::Both => "Both",
        }
    }

    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|w| w.name() == name)
    }

    /// Whether the exterior goes round, and the interior.
    pub fn sides(self) -> [bool; 2] {
        [
            matches!(self, Self::Exterior | Self::Both),
            matches!(self, Self::Interior | Self::Both),
        ]
    }
}

/// Where the layers of a type of wall turn the corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Wrapping {
    pub openings: Wrap,
    /// Those that meet no other wall.
    pub ends: Wrap,
}

impl Wrapping {
    fn is_none(&self) -> bool {
        *self == Self::default()
    }
}

/// Wall layers from exterior to interior, with the core in the middle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "StoredStructure")]
pub struct WallStructure {
    exterior: Vec<Layer>,
    core: Vec<Layer>,
    interior: Vec<Layer>,
    #[serde(skip_serializing_if = "Wrapping::is_none")]
    wrapping: Wrapping,
}

/// Layers as read from a file, before they are checked.
#[derive(Deserialize)]
struct StoredStructure {
    exterior: Vec<Layer>,
    core: Vec<Layer>,
    interior: Vec<Layer>,
    #[serde(default)]
    wrapping: Wrapping,
}

impl TryFrom<StoredStructure> for WallStructure {
    type Error = Error;

    fn try_from(s: StoredStructure) -> Result<Self> {
        Ok(Self::new(s.exterior, s.core, s.interior)?.with_wrapping(s.wrapping))
    }
}

fn thickness(layers: &[Layer]) -> f64 {
    layers.iter().map(|l| l.thickness).sum()
}

impl WallStructure {
    pub fn new(exterior: Vec<Layer>, core: Vec<Layer>, interior: Vec<Layer>) -> Result<Self> {
        for layer in exterior.iter().chain(&core).chain(&interior) {
            let ok = match layer.function {
                LayerFunction::Membrane => layer.thickness == 0.0,
                _ => layer.thickness.is_finite() && layer.thickness > 0.0,
            };
            if !ok {
                return Err(Error::InvalidValue(
                    "layers need a positive thickness, and membranes a zero one".into(),
                ));
            }
        }
        if thickness(&core) < MIN_SIZE {
            return Err(Error::InvalidValue("the wall core has no thickness".into()));
        }
        Ok(Self {
            exterior,
            core,
            interior,
            wrapping: Wrapping::default(),
        })
    }

    /// The same layers, turning the corner in other places.
    pub fn with_wrapping(self, wrapping: Wrapping) -> Self {
        Self { wrapping, ..self }
    }

    pub fn wrapping(&self) -> Wrapping {
        self.wrapping
    }

    /// A single structural layer.
    pub fn single(width: f64) -> Result<Self> {
        Self::new(
            vec![],
            vec![Layer::new(LayerFunction::Structure, width)],
            vec![],
        )
    }

    pub fn exterior(&self) -> &[Layer] {
        &self.exterior
    }

    pub fn core(&self) -> &[Layer] {
        &self.core
    }

    pub fn interior(&self) -> &[Layer] {
        &self.interior
    }

    pub fn width(&self) -> f64 {
        thickness(&self.exterior) + thickness(&self.core) + thickness(&self.interior)
    }

    /// Where one layer meets the next, as shares of the way from the exterior
    /// to the interior.
    pub fn joints(&self) -> Vec<f64> {
        let layers = self.exterior.iter().chain(&self.core).chain(&self.interior);
        let layers = layers.filter(|l| l.thickness > 0.0);
        let mut depth = 0.0;
        let mut joints: Vec<_> = layers
            .map(|l| {
                depth += l.thickness;
                depth / self.width()
            })
            .collect();
        joints.pop();
        joints
    }

    /// Thickness of the only layer, if there is just one.
    pub(crate) fn single_layer(&self) -> Option<f64> {
        match (&self.exterior[..], &self.core[..], &self.interior[..]) {
            ([], [only], []) => Some(only.thickness),
            _ => None,
        }
    }

    pub(crate) fn layers_mut(&mut self) -> impl Iterator<Item = &mut Layer> {
        self.exterior
            .iter_mut()
            .chain(&mut self.core)
            .chain(&mut self.interior)
    }

    /// Distance from the wall centreline to `line`, positive towards the exterior.
    pub fn location_offset(&self, line: LocationLine) -> f64 {
        let half = self.width() / 2.0;
        let core_exterior = half - thickness(&self.exterior);
        let core_interior = thickness(&self.interior) - half;
        match line {
            LocationLine::WallCenterline => 0.0,
            LocationLine::CoreCenterline => (core_exterior + core_interior) / 2.0,
            LocationLine::FinishFaceExterior => half,
            LocationLine::FinishFaceInterior => -half,
            LocationLine::CoreFaceExterior => core_exterior,
            LocationLine::CoreFaceInterior => core_interior,
        }
    }
}

/// The plane within the wall that stays put when its type changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LocationLine {
    #[default]
    WallCenterline,
    CoreCenterline,
    FinishFaceExterior,
    FinishFaceInterior,
    CoreFaceExterior,
    CoreFaceInterior,
}

impl LocationLine {
    pub const ALL: [Self; 6] = [
        Self::WallCenterline,
        Self::CoreCenterline,
        Self::FinishFaceExterior,
        Self::FinishFaceInterior,
        Self::CoreFaceExterior,
        Self::CoreFaceInterior,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::WallCenterline => "Wall Centerline",
            Self::CoreCenterline => "Core Centerline",
            Self::FinishFaceExterior => "Finish Face: Exterior",
            Self::FinishFaceInterior => "Finish Face: Interior",
            Self::CoreFaceExterior => "Core Face: Exterior",
            Self::CoreFaceInterior => "Core Face: Interior",
        }
    }

    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|l| l.name() == name)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum TopConstraint {
    /// The top follows `level`, plus an offset.
    Level { level: ElementId, offset: f64 },
    /// The top is an explicit height above the base.
    Unconnected { height: f64 },
}

/// How far a new wall runs from the level it is drawn on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WallExtent {
    /// "Height": up to another level.
    UpToLevel(ElementId),
    /// "Height": up by an explicit amount.
    Up(f64),
    /// "Depth": down to another level.
    DownToLevel(ElementId),
    /// "Depth": down by an explicit amount.
    Down(f64),
}

/// The wall tool's settings for one segment.
#[derive(Debug, Clone, PartialEq)]
pub struct WallPlacement {
    pub wall_type: ElementId,
    /// The active level.
    pub level: ElementId,
    /// The line as drawn. The exterior is on its left unless `flipped`.
    pub line: Line2,
    pub extent: WallExtent,
    pub base_offset: f64,
    /// Only meaningful when the top is constrained to a level.
    pub top_offset: f64,
    pub location_line: LocationLine,
    /// Distance from the drawn line to the location line, positive towards the exterior.
    pub offset: f64,
    pub flipped: bool,
    pub room_bounding: bool,
    pub structural: bool,
    /// Whether its ends join the walls that they meet.
    pub joins: bool,
}

impl WallPlacement {
    /// A placement with the tool's defaults: centreline, no offsets, not flipped.
    pub fn new(wall_type: ElementId, level: ElementId, line: Line2, extent: WallExtent) -> Self {
        Self {
            wall_type,
            level,
            line,
            extent,
            base_offset: 0.0,
            top_offset: 0.0,
            location_line: LocationLine::default(),
            offset: 0.0,
            flipped: false,
            room_bounding: true,
            structural: false,
            joins: true,
        }
    }
}

/// What one end of a wall does where it meets other walls.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WallJoin {
    /// Shares the corner evenly with the others.
    #[default]
    Miter,
    /// Runs on to the far face of the others, which stop at its side.
    Butt,
    /// The same, but cut square to itself.
    Square,
    /// Ends where it was drawn. Nothing joins to it.
    Free,
}

impl WallJoin {
    pub const ALL: [Self; 4] = [Self::Miter, Self::Butt, Self::Square, Self::Free];

    pub fn name(self) -> &'static str {
        match self {
            Self::Miter => "Mitred",
            Self::Butt => "Butted",
            Self::Square => "Squared off",
            Self::Free => "Not joined",
        }
    }

    /// Whether it makes the corner by itself.
    pub(crate) fn leads(self) -> bool {
        matches!(self, Self::Butt | Self::Square)
    }

    fn all_usual(joins: &[Self; 2]) -> bool {
        *joins == [Self::Miter; 2]
    }
}

/// Stored state of a wall. Everything else is derived from this, its type and its levels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Wall {
    /// Where the location line runs in plan.
    pub line: Line2,
    pub location_line: LocationLine,
    pub flipped: bool,
    pub base_level: ElementId,
    pub base_offset: f64,
    pub top: TopConstraint,
    pub room_bounding: bool,
    pub structural: bool,
    /// A roof that the top follows the underside of, where it passes beneath.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attached: Option<ElementId>,
    /// What its foot stands on, whatever its base offset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standing: Option<ElementId>,
    /// How far it leans from upright, in radians, towards its exterior.
    #[serde(default, skip_serializing_if = "is_upright")]
    pub slant: f64,
    /// How its start and its end join others.
    #[serde(default, skip_serializing_if = "WallJoin::all_usual")]
    pub joins: [WallJoin; 2],
    /// Walls that it runs through where they cross, whichever usually would.
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub through: std::collections::BTreeSet<ElementId>,
    /// The grid of a curtain wall, if not laid out by its type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glazing: Option<Box<crate::Glazing>>,
    /// Its outline from the side, if it is not a rectangle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<Box<crate::wall_profile::WallProfile>>,
}

fn is_upright(slant: &f64) -> bool {
    *slant == 0.0
}

impl Wall {
    /// `line` moved by `distance` towards the exterior.
    pub fn towards_exterior(&self, line: Line2, distance: f64) -> Line2 {
        line.offset_left(if self.flipped { -distance } else { distance })
    }
}

/// Resolved geometry of a wall, before joins and openings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WallGeometry {
    pub location_line: Line2,
    pub centerline: Line2,
    pub exterior_face: Line2,
    pub interior_face: Line2,
    pub base_elevation: f64,
    pub top_elevation: f64,
    pub width: f64,
}

impl WallGeometry {
    pub(crate) fn resolve(wall: &Wall, structure: &WallStructure, base: f64, top: f64) -> Self {
        let width = structure.width();
        let centerline =
            wall.towards_exterior(wall.line, -structure.location_offset(wall.location_line));
        Self {
            location_line: wall.line,
            centerline,
            exterior_face: wall.towards_exterior(centerline, width / 2.0),
            interior_face: wall.towards_exterior(centerline, -width / 2.0),
            base_elevation: base,
            top_elevation: top,
            width,
        }
    }

    pub fn length(&self) -> f64 {
        self.location_line.length()
    }

    pub fn height(&self) -> f64 {
        self.top_elevation - self.base_elevation
    }

    /// Area of one face.
    pub fn area(&self) -> f64 {
        self.length() * self.height()
    }

    pub fn volume(&self) -> f64 {
        self.area() * self.width
    }
}
