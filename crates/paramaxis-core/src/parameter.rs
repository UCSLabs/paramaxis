//! Typed, named values carried by types and instances.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::formula::Formula;
use crate::{Category, ElementId, Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DataType {
    Length,
    Area,
    Volume,
    Angle,
    Number,
    Integer,
    Text,
    YesNo,
    Material,
    Url,
    /// Reference to another element.
    Element,
    Currency,
    /// One of a fixed list of options. Built-in parameters only.
    Choice,
}

/// A parameter value in internal units.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Value {
    Length(f64),
    Area(f64),
    Volume(f64),
    Angle(f64),
    Number(f64),
    Integer(i64),
    Text(String),
    YesNo(bool),
    Material(Option<ElementId>),
    Url(String),
    Element(Option<ElementId>),
    Currency(f64),
    Choice(String),
}

impl Value {
    pub fn data_type(&self) -> DataType {
        match self {
            Self::Length(_) => DataType::Length,
            Self::Area(_) => DataType::Area,
            Self::Volume(_) => DataType::Volume,
            Self::Angle(_) => DataType::Angle,
            Self::Number(_) => DataType::Number,
            Self::Integer(_) => DataType::Integer,
            Self::Text(_) => DataType::Text,
            Self::YesNo(_) => DataType::YesNo,
            Self::Material(_) => DataType::Material,
            Self::Url(_) => DataType::Url,
            Self::Element(_) => DataType::Element,
            Self::Currency(_) => DataType::Currency,
            Self::Choice(_) => DataType::Choice,
        }
    }

    /// Checks the value against a parameter's data type and rejects NaN and infinity.
    pub(crate) fn check(&self, data_type: DataType, parameter: &str) -> Result<()> {
        if self.data_type() != data_type {
            return Err(Error::TypeMismatch {
                parameter: parameter.into(),
            });
        }
        match self {
            Self::Length(v)
            | Self::Area(v)
            | Self::Volume(v)
            | Self::Angle(v)
            | Self::Number(v)
            | Self::Currency(v)
                if !v.is_finite() =>
            {
                Err(Error::InvalidValue(format!(
                    "{parameter:?} must be a finite number"
                )))
            }
            _ => Ok(()),
        }
    }
}

/// Heading a parameter is listed under.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ParameterGroup {
    Constraints,
    Construction,
    Graphics,
    Structural,
    Dimensions,
    IdentityData,
    Phasing,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ParameterScope {
    /// One value shared by every instance of the type.
    Type,
    Instance,
}

/// Stable identity of a shared parameter across documents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SharedGuid(pub u128);

impl SharedGuid {
    /// A new one, from random bits.
    pub fn random(bits: [u8; 16]) -> Self {
        // Marked as made that way, as others are.
        let bits = u128::from_be_bytes(bits);
        let version = bits & !(0xf << 76) | 4 << 76;
        Self(version & !(0b11 << 62) | 0b10 << 62)
    }

    /// As it is written, with or without the hyphens and braces.
    pub fn read(text: &str) -> Option<Self> {
        let digits: String = text
            .trim_matches(['{', '}'])
            .chars()
            .filter(|c| *c != '-')
            .collect();
        let is_one = digits.len() == 32 && digits.chars().all(|c| c.is_ascii_hexdigit());
        is_one.then(|| u128::from_str_radix(&digits, 16).ok().map(Self))?
    }
}

impl std::fmt::Display for SharedGuid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let d = format!("{:032x}", self.0);
        let parts = [&d[..8], &d[8..12], &d[12..16], &d[16..20], &d[20..]];
        f.write_str(&parts.join("-"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParameterSource {
    BuiltIn,
    Project,
    Shared(SharedGuid),
    Family,
}

impl ParameterSource {
    /// Whether tags can show the parameter. Project and family parameters can
    /// not, because a tag family has no way to identify them.
    pub fn is_taggable(self) -> bool {
        matches!(self, Self::BuiltIn | Self::Shared(_))
    }
}

macro_rules! built_ins {
    ($($variant:ident, $name:literal, $ty:ident, $group:ident, $scope:ident;)*) => {
        /// Parameters defined by the application.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        pub enum BuiltIn { $($variant),* }

        impl BuiltIn {
            pub const ALL: &'static [BuiltIn] = &[$(BuiltIn::$variant),*];

            pub fn name(self) -> &'static str {
                match self { $(Self::$variant => $name),* }
            }

            pub fn data_type(self) -> DataType {
                match self { $(Self::$variant => DataType::$ty),* }
            }

            pub fn group(self) -> ParameterGroup {
                match self { $(Self::$variant => ParameterGroup::$group),* }
            }

            pub fn scope(self) -> ParameterScope {
                match self { $(Self::$variant => ParameterScope::$scope),* }
            }
        }
    };
}

built_ins! {
    LocationLine, "Location Line", Choice, Constraints, Instance;
    BaseConstraint, "Base Constraint", Element, Constraints, Instance;
    BaseOffset, "Base Offset", Length, Constraints, Instance;
    TopConstraint, "Top Constraint", Element, Constraints, Instance;
    UnconnectedHeight, "Unconnected Height", Length, Constraints, Instance;
    TopOffset, "Top Offset", Length, Constraints, Instance;
    RoomBounding, "Room Bounding", YesNo, Constraints, Instance;
    Structural, "Structural", YesNo, Structural, Instance;
    Length, "Length", Length, Dimensions, Instance;
    Area, "Area", Area, Dimensions, Instance;
    Volume, "Volume", Volume, Dimensions, Instance;
    Elevation, "Elevation", Length, Constraints, Instance;
    Name, "Name", Text, IdentityData, Instance;
    Mark, "Mark", Text, IdentityData, Instance;
    Comments, "Comments", Text, IdentityData, Instance;
    Level, "Level", Element, Constraints, Instance;
    SillHeight, "Sill Height", Length, Constraints, Instance;
    HeadHeight, "Head Height", Length, Constraints, Instance;
    OpeningWidth, "Width", Length, Dimensions, Instance;
    OpeningHeight, "Height", Length, Dimensions, Instance;
    HeightOffset, "Height Offset From Level", Length, Constraints, Instance;
    PatternAcross, "Pattern Start Across", Length, Graphics, Instance;
    PatternUp, "Pattern Start Up", Length, Graphics, Instance;
    PatternTurn, "Pattern Angle", Angle, Graphics, Instance;
    SpanDirection, "Span Direction", Angle, Structural, Instance;
    SpansBothWays, "Spans Both Ways", YesNo, Structural, Instance;
    EdgeOffset, "Offset From Edge", Length, Constraints, Instance;
    WallOffset, "Offset From Wall", Length, Constraints, Instance;
    OnInterior, "On Interior Face", YesNo, Constraints, Instance;
    ReturnLength, "Return Length", Length, Constraints, Instance;
    RafterCut, "Rafter Cut", Choice, Construction, Instance;
    UpOffset, "Vertical Offset", Length, Constraints, Instance;
    FarClip, "Far Clip Offset", Length, Constraints, Instance;
    RunWidth, "Run Width", Length, Dimensions, Instance;
    HasRailings, "Railings", YesNo, Construction, Instance;
    StairRailing, "Railing Type", Element, Construction, Instance;
    CutsFloors, "Cuts Floors Above", YesNo, Construction, Instance;
    SquareToSlope, "Cut Square To Slope", YesNo, Construction, Instance;
    HasWinders, "Winders at Turns", YesNo, Construction, Instance;
    RiserCount, "Number of Risers", Integer, Dimensions, Instance;
    RiserHeight, "Riser Height", Length, Dimensions, Instance;
    RailHeight, "Rail Height", Length, Dimensions, Instance;
    WrapsAtOpenings, "Wrapping at Openings", Choice, Construction, Type;
    WrapsAtEnds, "Wrapping at Ends", Choice, Construction, Type;
    FrameWidth, "Frame Width", Length, Construction, Type;
    FrameDepth, "Frame Depth", Length, Construction, Type;
    FrameSetback, "Frame Setback", Length, Construction, Type;
    PanesAcross, "Panes Across", Integer, Construction, Type;
    PanesUp, "Panes Up", Integer, Construction, Type;
    FrameMaterial, "Frame Material", Material, Construction, Type;
    PanelMaterial, "Panel Material", Material, Construction, Type;
    GlassMaterial, "Glass Material", Material, Construction, Type;
    FinishMaterial, "Finish Material", Material, Construction, Type;
    MaxRiser, "Maximum Riser Height", Length, Construction, Type;
    TreadDepth, "Tread Depth", Length, Construction, Type;
    StairSupport, "Support", Choice, Construction, Type;
    SupportWidth, "Support Width", Length, Construction, Type;
    SupportDepth, "Support Depth", Length, Construction, Type;
    TreadThickness, "Tread Thickness", Length, Construction, Type;
    RiserBoards, "Riser Boards", YesNo, Construction, Type;
    TreadMaterial, "Tread Material", Material, Construction, Type;
    SupportMaterial, "Support Material", Material, Construction, Type;
    RampSlope, "Length for Each Unit of Rise", Number, Construction, Type;
    PanelWidth, "Maximum Panel Width", Length, Construction, Type;
    PanelHeight, "Maximum Panel Height", Length, Construction, Type;
    MullionWidth, "Mullion Width", Length, Construction, Type;
    Rotation, "Rotation", Angle, Constraints, Instance;
    Contents, "Text", Text, IdentityData, Instance;
    EqualityDisplay, "Show EQ When Equally Spaced", YesNo, Graphics, Instance;
    NumberRisers, "Number the Risers", YesNo, Graphics, Instance;
    FirstNumber, "First Number", Integer, Graphics, Instance;
    RowSpacing, "Spacing", Length, Graphics, Instance;
    Leader, "Leader Line", YesNo, Graphics, Instance;
    FreeEnd, "Leader Ends Anywhere", YesNo, Graphics, Instance;
    TagOrientation, "Orientation", Choice, Graphics, Instance;
    TagAngle, "Angle", Angle, Graphics, Instance;
    UpperLimit, "Upper Limit", Element, Constraints, Instance;
    LimitOffset, "Limit Offset", Length, Constraints, Instance;
    Number, "Number", Text, IdentityData, Instance;
    Department, "Department", Text, IdentityData, Instance;
    Occupancy, "Occupancy", Text, IdentityData, Instance;
    Perimeter, "Perimeter", Length, Dimensions, Instance;
    StartOffset, "Start Level Offset", Length, Constraints, Instance;
    EndOffset, "End Level Offset", Length, Constraints, Instance;
    ZJustification, "z Justification", Choice, Constraints, Instance;
    StartExtension, "Start Extension", Length, Constraints, Instance;
    EndExtension, "End Extension", Length, Constraints, Instance;
    StartCutback, "Start Join Cutback", Length, Constraints, Instance;
    EndCutback, "End Join Cutback", Length, Constraints, Instance;
    Spacing, "Spacing", Length, Construction, Instance;
    Cover, "Rebar Cover", Length, Construction, Instance;
    Quantity, "Quantity", Integer, Dimensions, Instance;
    TotalLength, "Total Length", Length, Dimensions, Instance;
    Weight, "Weight (kg)", Number, Dimensions, Instance;
    System, "System", Element, Constraints, Instance;
    RunDiameter, "Diameter", Length, Dimensions, Instance;
    Slope, "Slope (%)", Number, Dimensions, Instance;
    Flow, "Flow (L/s)", Number, Dimensions, Instance;
    Velocity, "Velocity (m/s)", Number, Dimensions, Instance;
    GroundDepth, "Depth of Ground", Length, Construction, Instance;
    Excavated, "Dug Out by Floors", YesNo, Construction, Instance;
    Excavation, "Dug Out", Volume, Dimensions, Instance;
    MassHeight, "Mass Height", Length, Dimensions, Instance;
    TopSize, "Size at Top (%)", Number, Dimensions, Instance;
    Slant, "Slant", Angle, Constraints, Instance;
    GrossFloorArea, "Gross Floor Area", Area, Dimensions, Instance;
    ContourInterval, "Contour Interval", Length, Graphics, Instance;
    GroundMaterial, "Material", Material, Construction, Instance;
    WalkingTime, "Walking Time (s)", Number, Dimensions, Instance;
    PlanLength, "Plan Length", Length, Construction, Type;
    Diameter, "Diameter", Length, Construction, Type;
    WebThickness, "Web Thickness", Length, Construction, Type;
    FlangeThickness, "Flange Thickness", Length, Construction, Type;
    Panels, "Panels", Integer, Construction, Type;
    StructuralMaterial, "Structural Material", Choice, Construction, Type;
    PhaseCreated, "Phase Created", Element, Phasing, Instance;
    PhaseDemolished, "Phase Demolished", Element, Phasing, Instance;
    PartMaterial, "Material", Text, Construction, Instance;
    PartThickness, "Part Thickness", Length, Dimensions, Instance;
    PartOf, "Part Of", Text, IdentityData, Instance;
    WorkPlane, "Work Plane", Text, Constraints, Instance;
    TextDepth, "Depth", Length, Dimensions, Instance;
    TextAlign, "Horizontal Align", Choice, Graphics, Instance;
    TextWidth, "Wrap Width", Length, Dimensions, Instance;
    TextFinish, "Finish", Choice, Graphics, Instance;
    TextHeight, "Height", Length, Dimensions, Type;
    TickMark, "Tick Mark", Choice, Graphics, Type;
    LengthUnits, "Units", Choice, Dimensions, Type;
    DecimalPlaces, "Decimal Places", Integer, Dimensions, Type;
    LengthPrefix, "Prefix", Text, Dimensions, Type;
    LengthSuffix, "Suffix", Text, Dimensions, Type;
    AlternateUnits, "Alternate Units", Choice, Dimensions, Type;
    AlternateBelow, "Alternate Units Below", YesNo, Dimensions, Type;
    WitnessGap, "Gap to Element", Length, Graphics, Type;
    WitnessExtension, "Witness Line Extension", Length, Graphics, Type;
    LineExtension, "Dimension Line Extension", Length, Graphics, Type;
    TextBold, "Bold", YesNo, Graphics, Type;
    TextItalic, "Italic", YesNo, Graphics, Type;
    FillPattern, "Fill Pattern", Choice, Graphics, Type;
    Background, "Background", Material, Graphics, Type;
    Masking, "Masking", YesNo, Graphics, Type;
    Outlined, "Outline", YesNo, Graphics, Type;
    IsDashed, "Dashed", YesNo, Graphics, Instance;
    LineStyle, "Line Style", Element, Graphics, Instance;
    Thickness, "Thickness", Length, Construction, Type;
    Width, "Width", Length, Construction, Type;
    Height, "Height", Length, Construction, Type;
    TagLabel, "Label", Text, Graphics, Type;
    TagArrow, "Leader Arrowhead", YesNo, Graphics, Type;
    TypeMark, "Type Mark", Text, IdentityData, Type;
    TypeComments, "Type Comments", Text, IdentityData, Type;
    Keynote, "Keynote", Text, IdentityData, Type;
    SheetNumber, "Sheet Number", Text, IdentityData, Instance;
    SheetName, "Sheet Name", Text, IdentityData, Instance;
    SheetSize, "Sheet Size", Text, Other, Instance;
    DrawnBy, "Drawn By", Text, IdentityData, Instance;
    CheckedBy, "Checked By", Text, IdentityData, Instance;
    SheetIssueDate, "Sheet Issue Date", Text, IdentityData, Instance;
    ViewName, "View Name", Text, IdentityData, Instance;
    ViewType, "View Type", Text, IdentityData, Instance;
    AssociatedLevel, "Associated Level", Text, IdentityData, Instance;
    ViewScale, "View Scale", Text, Graphics, Instance;
    ViewDetail, "Detail Level", Text, Graphics, Instance;
    ViewPhase, "Phase", Text, Phasing, Instance;
    ViewTemplate, "View Template", Text, IdentityData, Instance;
    ScopeHeight, "Height", Length, Dimensions, Instance;
    ScopeBox, "Scope Box", Element, Constraints, Instance;
    CircuitNumber, "Circuit Number", Integer, IdentityData, Instance;
    CircuitPanel, "Panel", Text, IdentityData, Instance;
    LoadName, "Load Name", Text, IdentityData, Instance;
    ApparentLoad, "Apparent Load (VA)", Number, Other, Instance;
    CircuitCurrent, "Current (A)", Number, Other, Instance;
    CircuitRating, "Rating (A)", Number, Other, Instance;
    PostSpacing, "Maximum Post Spacing", Length, Construction, Type;
    PostWidth, "Post Width", Length, Construction, Type;
    LowerRails, "Rails Under the Handrail", Integer, Construction, Type;
    BalusterSpacing, "Baluster Spacing", Length, Construction, Type;
    GlassPanels, "Glass Panels", YesNo, Construction, Type;
    TextMaterial, "Material", Material, Graphics, Instance;
    RailMaterial, "Material", Material, Construction, Type;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ParameterId {
    BuiltIn(BuiltIn),
    /// A project, shared or family parameter.
    User(ElementId),
}

impl From<BuiltIn> for ParameterId {
    fn from(p: BuiltIn) -> Self {
        Self::BuiltIn(p)
    }
}

impl From<ElementId> for ParameterId {
    fn from(id: ElementId) -> Self {
        Self::User(id)
    }
}

/// What a user-defined parameter attaches to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) enum Binding {
    Categories(BTreeSet<Category>),
    Family(ElementId),
}

/// Definition of a user parameter. The data type is fixed once created.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewParameter {
    pub name: String,
    pub data_type: DataType,
    pub group: ParameterGroup,
    pub scope: ParameterScope,
    /// Set to make this a shared parameter.
    pub shared: Option<SharedGuid>,
    /// What it is for, to show beside it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub about: String,
}

/// The most letters that there can be about a parameter.
pub const MOST_ABOUT: usize = 250;

impl NewParameter {
    pub fn new(name: &str, data_type: DataType, scope: ParameterScope) -> Self {
        Self {
            name: name.into(),
            data_type,
            group: ParameterGroup::Other,
            scope,
            shared: None,
            about: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct UserParameter {
    pub def: NewParameter,
    pub binding: Binding,
    /// Value where none is stored. Always present on family parameters.
    pub default: Option<Value>,
    pub formula: Option<Formula>,
}

impl UserParameter {
    pub fn source(&self) -> ParameterSource {
        match (self.def.shared, &self.binding) {
            (Some(guid), _) => ParameterSource::Shared(guid),
            (None, Binding::Categories(_)) => ParameterSource::Project,
            (None, Binding::Family(_)) => ParameterSource::Family,
        }
    }
}

/// A parameter as seen on one element.
#[derive(Debug, Clone, PartialEq)]
pub struct Parameter {
    pub id: ParameterId,
    pub name: String,
    pub data_type: DataType,
    pub group: ParameterGroup,
    pub scope: ParameterScope,
    pub source: ParameterSource,
    /// `None` when a project parameter has never been filled in.
    pub value: Option<Value>,
    pub read_only: bool,
}
