//! The fixed, built-in classification of elements and its default graphics.

use serde::{Deserialize, Serialize};

use crate::{ElementId, Error, Graphics, Result};

/// How a category behaves across views.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CategoryKind {
    /// 3D; appears in all views.
    Model,
    /// Belongs to a single view, or marks a datum.
    Annotation,
    AnalyticalModel,
    Imported,
    /// Views, sheets and schedules, which are listed and not drawn.
    Listed,
}

macro_rules! categories {
    ($($variant:ident, $name:literal, $kind:ident, $system:literal, $cut:literal, [$($sub:literal),*];)*) => {
        /// A built-in category. Users cannot add to this list.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        pub enum Category { $($variant),* }

        impl Category {
            pub const ALL: &'static [Category] = &[$(Category::$variant),*];

            pub fn name(self) -> &'static str {
                match self { $(Self::$variant => $name),* }
            }

            pub fn kind(self) -> CategoryKind {
                match self { $(Self::$variant => CategoryKind::$kind),* }
            }

            /// Whether families of this category are built in rather than loadable.
            pub fn is_system(self) -> bool {
                match self { $(Self::$variant => $system),* }
            }

            /// Whether elements of this category are drawn cut, and so have a cut line weight.
            pub fn is_cuttable(self) -> bool {
                match self { $(Self::$variant => $cut),* }
            }

            /// Whether elements of this category are set into walls.
            pub fn is_hosted(self) -> bool {
                matches!(self, Self::Doors | Self::Windows | Self::WallOpenings)
            }

            /// Whether families of this category are only for drawing with.
            pub fn is_for_drawings(self) -> bool {
                matches!(self, Self::DetailItems | Self::Symbols)
            }

            /// Whether elements of this category have a boundary and a thickness.
            pub fn is_slab(self) -> bool {
                matches!(self, Self::Floors | Self::Roofs | Self::Ceilings | Self::Soffits)
            }

            /// Subcategories every document starts with.
            pub fn built_in_subcategories(self) -> &'static [&'static str] {
                match self { $(Self::$variant => &[$($sub),*]),* }
            }
        }
    };
}

// variant, name, kind, system families only, cuttable, built-in subcategories
categories! {
    Walls, "Walls", Model, true, true, ["Common Edges", "Hidden Lines"];
    Floors, "Floors", Model, true, true, ["Common Edges", "Hidden Lines"];
    Roofs, "Roofs", Model, true, true, ["Common Edges", "Hidden Lines"];
    Ceilings, "Ceilings", Model, true, true, ["Common Edges", "Hidden Lines"];
    Soffits, "Roof Soffits", Model, true, true, ["Common Edges", "Hidden Lines"];
    Doors, "Doors", Model, false, true, ["Frame/Mullion", "Glass", "Opening", "Panel"];
    Windows, "Windows", Model, false, true, ["Frame/Mullion", "Glass", "Opening", "Sill/Head"];
    WallOpenings, "Wall Openings", Model, true, true, [];
    Shafts, "Shaft Openings", Model, true, false, [];
    Stairs, "Stairs", Model, true, true, [];
    Ramps, "Ramps", Model, true, true, [];
    Railings, "Railings", Model, true, false, [];
    WallSweeps, "Wall Sweeps", Model, true, true, [];
    WallReveals, "Reveals", Model, true, true, [];
    Fascias, "Fascias", Model, true, true, [];
    Gutters, "Gutters", Model, true, true, [];
    SlabEdges, "Slab Edges", Model, true, true, [];
    StructuralFraming, "Structural Framing", Model, true, true, [];
    StructuralColumns, "Structural Columns", Model, true, true, [];
    BeamSystems, "Structural Beam Systems", Model, true, true, [];
    Trusses, "Structural Trusses", Model, true, true, [];
    Foundations, "Structural Foundations", Model, true, true, [];
    Rebar, "Structural Rebar", Model, true, true, [];
    Connections, "Structural Connections", Model, true, true, [];
    Columns, "Columns", Model, false, true, ["Hidden Lines"];
    Furniture, "Furniture", Model, false, false, ["Hidden Lines"];
    Casework, "Casework", Model, false, false, [];
    PlumbingFixtures, "Plumbing Fixtures", Model, false, false, [];
    LightingFixtures, "Lighting Fixtures", Model, false, false, [];
    Ducts, "Ducts", Model, true, true, [];
    Pipes, "Pipes", Model, true, true, [];
    CableTrays, "Cable Trays", Model, true, true, [];
    Conduits, "Conduits", Model, true, true, [];
    AirTerminals, "Air Terminals", Model, false, false, [];
    MechanicalEquipment, "Mechanical Equipment", Model, false, false, [];
    PlumbingEquipment, "Plumbing Equipment", Model, false, false, [];
    Sprinklers, "Sprinklers", Model, false, false, [];
    ElectricalEquipment, "Electrical Equipment", Model, false, false, [];
    ElectricalFixtures, "Electrical Fixtures", Model, false, false, [];
    Wires, "Wires", Annotation, true, false, [];
    Equipment, "Specialty Equipment", Model, false, false, [];
    Rooms, "Rooms", Model, true, false, ["Interior Fill"];
    RoomSeparation, "Room Separation", Model, true, false, [];
    Areas, "Areas", Model, true, false, ["Interior Fill"];
    AreaBoundaries, "Area Boundaries", Model, true, false, [];
    Topography, "Topography", Model, true, true, [];
    GroundAreas, "Ground Areas", Model, true, false, [];
    ContourLabels, "Contour Labels", Annotation, true, false, [];
    Mass, "Mass", Model, true, true, [];
    Parts, "Parts", Model, true, true, [];
    PropertyLines, "Property Lines", Model, true, false, [];
    PathsOfTravel, "Paths of Travel", Annotation, true, false, [];
    Site, "Site", Model, false, false, [];
    Planting, "Planting", Model, false, false, [];
    Parking, "Parking", Model, false, false, [];
    GenericModels, "Generic Models", Model, false, true, ["Hidden Lines"];
    Levels, "Levels", Annotation, true, false, [];
    Grids, "Grids", Annotation, true, false, [];
    Sections, "Sections", Annotation, true, false, [];
    ReferencePlanes, "Reference Planes", Annotation, true, false, [];
    ScopeBoxes, "Scope Boxes", Annotation, true, false, [];
    Dimensions, "Dimensions", Annotation, true, false, [];
    Tags, "Tags", Annotation, true, false, [];
    SpotElevations, "Spot Elevations", Annotation, true, false, [];
    Lines, "Lines", Model, true, false, ["Thin Lines", "Medium Lines", "Wide Lines", "Hidden", "Centreline", "Overhead", "Beyond", "Demolished"];
    ModelText, "Model Text", Model, true, false, [];
    DetailLines, "Detail Lines", Annotation, true, false, [];
    FilledRegions, "Filled Regions", Annotation, true, false, [];
    DetailItems, "Detail Items", Annotation, false, false, [];
    Symbols, "Symbols", Annotation, false, false, [];
    TextNotes, "Text Notes", Annotation, true, false, [];
    DoorTags, "Door Tags", Annotation, false, false, [];
    TitleBlocks, "Title Blocks", Annotation, false, false, ["Thin Lines", "Wide Lines"];
    AnalyticalMembers, "Analytical Members", AnalyticalModel, true, false, [];
    Links, "Linked Projects", Imported, true, false, [];
    PointClouds, "Point Clouds", Imported, true, false, [];
    ImportedDrawings, "Imported Drawings", Imported, true, false, [];
    ImportsInFamilies, "Imports in Families", Imported, true, false, [];
    Views, "Views", Listed, true, false, [];
    Sheets, "Sheets", Listed, true, false, [];
    Schedules, "Schedules", Listed, true, false, [];
    ElectricalCircuits, "Electrical Circuits", Listed, true, false, [];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Color {
    /// What glass is drawn in wherever it is.
    pub const GLASS: Self = Self {
        r: 160,
        g: 204,
        b: 228,
    };
}

/// How a category or subcategory is drawn wherever a view says nothing else.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ObjectStyle {
    /// What it leaves out is as usual. Only views fade things.
    #[serde(default, skip_serializing_if = "Graphics::is_usual")]
    pub graphics: Graphics,
    pub material: Option<ElementId>,
}

impl ObjectStyle {
    pub(crate) fn validate(&self, category: Category) -> Result<()> {
        if self.graphics.halftone {
            return Err(Error::InvalidValue("only views fade things".into()));
        }
        if self.graphics.cut_weight.is_some() && !category.is_cuttable() {
            return Err(Error::InvalidValue(format!(
                "{} are never cut",
                category.name()
            )));
        }
        Ok(())
    }
}

impl Category {
    /// Lengths of duct, pipe, tray and conduit.
    pub fn is_run(self) -> bool {
        matches!(
            self,
            Self::Ducts | Self::Pipes | Self::CableTrays | Self::Conduits
        )
    }

    /// Things that runs lead to.
    pub fn is_equipment(self) -> bool {
        matches!(
            self,
            Self::AirTerminals
                | Self::MechanicalEquipment
                | Self::PlumbingEquipment
                | Self::PlumbingFixtures
                | Self::Sprinklers
                | Self::ElectricalEquipment
                | Self::ElectricalFixtures
                | Self::LightingFixtures
        )
    }

    /// Things that a circuit can feed.
    pub fn is_electrical(self) -> bool {
        matches!(
            self,
            Self::MechanicalEquipment
                | Self::PlumbingEquipment
                | Self::ElectricalEquipment
                | Self::ElectricalFixtures
                | Self::LightingFixtures
        )
    }
}
