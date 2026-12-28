//! The records a document stores. Every one is keyed by an [`ElementId`].

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::boundary_walls::LineWalls;
use crate::formula::Formula;
use crate::parameter::{ParameterId, UserParameter, Value};
use crate::wall::{Wall, WallStructure};
use crate::{Category, DataType, ObjectStyle, Point2};

/// Identifies a record for the life of the document. Never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct ElementId(pub(crate) u64);

impl ElementId {
    /// The number shown to users. Elements created together have numbers close together.
    pub fn number(self) -> u64 {
        self.0
    }
}

impl fmt::Display for ElementId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FamilyKind {
    /// Built in; cannot be loaded or deleted.
    System,
    /// Authored separately and loaded into the project.
    Loadable,
    /// A one-off authored inside the project: one type, one instance.
    InPlace,
}

pub(crate) type Values = BTreeMap<ParameterId, Value>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Family {
    pub name: String,
    pub category: Category,
    pub kind: FamilyKind,
    /// What a door or window family looks like. Older files do not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub design: Option<Design>,
    /// What it is made of. Doors and windows without any use their design.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub solids: Vec<crate::Solid>,
    /// Planes that its parts can be tied to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub planes: Vec<crate::FamilyPlane>,
}

/// What fills an opening in a wall.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Design {
    SingleDoor,
    DoubleDoor,
    SlidingDoor,
    /// A frame with nothing in it.
    Doorway,
    FixedWindow,
    CasementWindow,
    SlidingWindow,
    GlazedDoor,
    GlazedDoubleDoor,
    /// Glazed leaves that fold against one side.
    FoldingDoor,
    /// One that slides into the wall.
    PocketDoor,
    GarageDoor,
    DoubleCasementWindow,
    TopHungWindow,
    /// Two sashes, one above the other, that slide up and down.
    SashWindow,
}

impl Design {
    pub const ALL: [Self; 15] = [
        Self::SingleDoor,
        Self::DoubleDoor,
        Self::GlazedDoor,
        Self::GlazedDoubleDoor,
        Self::SlidingDoor,
        Self::FoldingDoor,
        Self::PocketDoor,
        Self::GarageDoor,
        Self::Doorway,
        Self::FixedWindow,
        Self::CasementWindow,
        Self::DoubleCasementWindow,
        Self::TopHungWindow,
        Self::SashWindow,
        Self::SlidingWindow,
    ];

    /// What the family that comes with it is called.
    pub fn name(self) -> &'static str {
        match self {
            Self::SingleDoor => "Single Door",
            Self::DoubleDoor => "Double Door",
            Self::SlidingDoor => "Sliding Door",
            Self::Doorway => "Doorway",
            Self::FixedWindow => "Fixed Window",
            Self::CasementWindow => "Casement Window",
            Self::SlidingWindow => "Sliding Window",
            Self::GlazedDoor => "Glazed Door",
            Self::GlazedDoubleDoor => "Glazed Double Door",
            Self::FoldingDoor => "Folding Door",
            Self::PocketDoor => "Pocket Door",
            Self::GarageDoor => "Garage Door",
            Self::DoubleCasementWindow => "Double Casement Window",
            Self::TopHungWindow => "Top Hung Window",
            Self::SashWindow => "Sash Window",
        }
    }

    pub fn category(self) -> Category {
        match self {
            Self::FixedWindow
            | Self::CasementWindow
            | Self::SlidingWindow
            | Self::DoubleCasementWindow
            | Self::TopHungWindow
            | Self::SashWindow => Category::Windows,
            _ => Category::Doors,
        }
    }

    /// What a family that does not say is taken to be.
    pub(crate) fn usual(category: Category) -> Option<Self> {
        match category {
            Category::Doors => Some(Self::SingleDoor),
            Category::Windows => Some(Self::FixedWindow),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct FamilyType {
    pub family: ElementId,
    pub name: String,
    /// Present exactly on types of the built-in wall, floor, roof and ceiling
    /// families. For the last three, the exterior is the top.
    pub structure: Option<WallStructure>,
    /// Present exactly on types of loadable door and window families.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<OpeningSize>,
    /// Present exactly on types of stair and ramp.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stair: Option<crate::StairRules>,
    /// Only on a wall type, which is then a curtain wall.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curtain: Option<crate::CurtainGrid>,
    /// Present exactly on types of structural families.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structural: Option<crate::StructuralType>,
    /// Present exactly on types of duct, pipe, tray and conduit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<crate::RunKind>,
    /// Only on types of hatched region that have been changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<crate::RegionStyle>,
    /// Only on types of dimension that have been changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dimension: Option<crate::DimensionStyle>,
    #[serde(with = "pairs", default, skip_serializing_if = "Values::is_empty")]
    pub values: Values,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Instance {
    pub type_id: ElementId,
    pub shape: Shape,
    /// The phase it is built in, if phases concern it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created: Option<ElementId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub demolished: Option<ElementId>,
    /// The design option it is part of, if not of the main model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub option: Option<ElementId>,
    /// The part of a shared project it is in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workset: Option<ElementId>,
    /// What draws it, if it is a line and not drawn as usual.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_style: Option<ElementId>,
    /// Held where it is, so that it is not moved or deleted by mistake.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    #[serde(with = "pairs", default, skip_serializing_if = "Values::is_empty")]
    pub values: Values,
    /// What it came with from another program.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub received: Option<Box<crate::Received>>,
}

impl Instance {
    /// What it has of its own that formulas can use, as text, to tell which are
    /// alike in that.
    pub fn own_values(&self) -> String {
        let mut own = String::new();
        for (id, value) in &self.values {
            if let ParameterId::User(id) = id {
                own += &format!("{id} {value:?};");
            }
        }
        own
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) enum Shape {
    Level(Level),
    Wall(Wall),
    Component(Component),
    Opening(Opening),
    Slab(Slab),
    Grid(Grid),
    Section(Section),
    Room(Room),
    Separator(Separator),
    Shaft(Shaft),
    Dimension(Dimension),
    Tag(Tag),
    Note(ViewNote),
    Stair(crate::stair::Stair),
    Railing(crate::stair::Railing),
    Import(crate::import::Import),
    Structural(crate::structure::Structural),
    Run(crate::services::Run),
    Site(crate::site::Site),
    Drafting(crate::drafting::Drafting),
    Plane(RefPlane),
    Part(crate::part::Part),
    Line(crate::plane::ModelLine),
    Text(crate::text::ModelText),
    Scope(crate::scope_box::ScopeBox),
}

/// Distances between parallel things, in a string.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Dimension {
    pub view: ElementId,
    pub references: Vec<crate::Reference>,
    /// A point that the line passes through.
    pub at: Point2,
    /// Lengths that stay as they are.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub locks: Vec<crate::lock::Lock>,
    /// Whether what it measures is kept equally spaced.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub equal: bool,
    /// Whether it then says so, and not how long each is.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub says_equal: bool,
}

/// Says something about an element, beside it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Tag {
    pub view: ElementId,
    pub target: ElementId,
    pub at: Point2,
    pub leader: bool,
    #[serde(default, skip_serializing_if = "crate::TagTurn::is_usual")]
    pub turn: crate::TagTurn,
    #[serde(default, skip_serializing_if = "crate::TagLine::is_usual")]
    pub line: crate::TagLine,
    /// What else it is about.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also: Vec<crate::TagHost>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct ViewNote {
    pub view: ElementId,
    #[serde(flatten)]
    pub note: crate::Note,
}

/// A hole through every floor, ceiling and roof between two heights.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Shaft {
    pub level: ElementId,
    pub base_offset: f64,
    pub top: crate::TopConstraint,
    pub loops: Vec<crate::Loop>,
    /// How each edge curves, as [`crate::Line2::bulge`]. Empty if all are straight.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bulges: Vec<Vec<f64>>,
    /// The one thing it goes through, where that and not its heights decides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub through: Option<Through>,
    /// The small roof of the dormer that it is the inside of, which it follows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dormer: Option<ElementId>,
    /// The wall that each edge of each loop follows. Empty if none do.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub walls: Vec<Vec<Option<crate::follow::EdgeWall>>>,
}

/// The floor, ceiling, roof or soffit that an opening is in.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Through {
    pub host: ElementId,
    /// Cut square to its slope, and not straight down.
    pub is_square: bool,
}

/// A way of looking at the model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct View {
    /// If absent, it goes by the name of its level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub kind: ViewKind,
    /// What rooms or areas are coloured by, if they are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_by: Option<crate::ParameterId>,
    /// The colour scheme they have instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_scheme: Option<ElementId>,
    /// Which corner the key to its colours is in.
    #[serde(default, skip_serializing_if = "crate::KeyCorner::is_usual")]
    pub key_corner: crate::KeyCorner,
    /// Where its settings come from, if not its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<ElementId>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub hidden_elements: BTreeSet<ElementId>,
    /// Elements drawn otherwise in it alone, over their category and filters.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub element_graphics: BTreeMap<ElementId, crate::Graphics>,
    /// The phase it shows, or the last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<ElementId>,
    /// An assembly that it shows by itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub only: Option<ElementId>,
    /// Opposite corners of the only part that it shows, lowest first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop: Option<[Point2; 2]>,
    /// The scope box that it is cropped to, which then decides its crop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope_box: Option<ElementId>,
    /// The outline inside those, if it is not simply a rectangle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop_shape: Option<crate::Loop>,
    /// Whether that is kept for later, and the view shows everything now.
    #[serde(default, skip_serializing_if = "crate::upright::is_off")]
    pub crop_off: bool,
    /// Whether the edges of it are left out.
    #[serde(default, skip_serializing_if = "crate::upright::is_off")]
    pub crop_unseen: bool,
    /// The view that it enlarges part of, which shows where.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub callout_of: Option<ElementId>,
    /// The view that it is only part of. It has the same writing and looks the
    /// same, but has a name and a crop of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_of: Option<ElementId>,
    /// Another level shown under its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underlay: Option<crate::Underlay>,
    /// Edges that it draws in its own way.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub linework: Vec<crate::ViewEdge>,
    /// What the project's own parameters are on it.
    #[serde(with = "pairs", default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: Values,
    #[serde(flatten)]
    pub settings: crate::ViewSettings,
}

impl View {
    pub fn new(kind: ViewKind) -> Self {
        Self {
            name: None,
            kind,
            color_by: None,
            color_scheme: None,
            key_corner: crate::KeyCorner::default(),
            template: None,
            hidden_elements: BTreeSet::new(),
            element_graphics: BTreeMap::new(),
            phase: None,
            only: None,
            crop: None,
            scope_box: None,
            crop_shape: None,
            crop_off: false,
            crop_unseen: false,
            callout_of: None,
            part_of: None,
            underlay: None,
            linework: vec![],
            values: Values::new(),
            settings: Default::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ViewKind {
    /// Looking down from a little above a level.
    FloorPlan { level: ElementId },
    /// Looking up from a little above a level, drawn as if reflected in the floor.
    CeilingPlan { level: ElementId },
    /// The areas that a scheme divides a level into.
    AreaPlan { level: ElementId, scheme: ElementId },
}

impl ViewKind {
    pub fn level(self) -> ElementId {
        match self {
            Self::FloorPlan { level }
            | Self::CeilingPlan { level }
            | Self::AreaPlan { level, .. } => level,
        }
    }

    /// The scheme of an area plan.
    pub fn scheme(self) -> Option<ElementId> {
        match self {
            Self::AreaPlan { scheme, .. } => Some(scheme),
            _ => None,
        }
    }

    pub fn is_ceiling(self) -> bool {
        matches!(self, Self::CeilingPlan { .. })
    }
}

/// A room or an area: a use given to whatever region is round a point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Room {
    pub name: String,
    pub number: String,
    pub level: ElementId,
    pub position: Point2,
    /// Height of its floor above the level.
    pub base_offset: f64,
    /// Height of its top above its upper level, or above its own without one.
    pub limit_offset: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upper: Option<ElementId>,
    /// The area scheme it belongs to. A room has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheme: Option<ElementId>,
}

/// A line that bounds rooms where there is no wall, or bounds areas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Separator {
    pub level: ElementId,
    pub line: crate::Line2,
    /// The area scheme it belongs to. One between rooms has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheme: Option<ElementId>,
    #[serde(default, skip_serializing_if = "LineWalls::is_none")]
    pub walls: LineWalls,
}

/// A named line to set buildings out from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Grid {
    pub name: String,
    pub line: crate::Line2,
    /// Whether its name is at its start, and at its end.
    #[serde(default = "Grid::usual", skip_serializing_if = "Grid::is_usual")]
    pub bubbles: [bool; 2],
    /// How far to the left of it, in millimetres on paper, its name is at each end.
    #[serde(default, skip_serializing_if = "Grid::is_straight")]
    pub elbows: [f64; 2],
    /// The lines and arcs that it goes on to, each from the end of the last.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub more: Vec<crate::Line2>,
    /// The scope box that it is drawn within, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope_box: Option<ElementId>,
}

impl Grid {
    pub fn parts(&self) -> impl Iterator<Item = crate::Line2> {
        [self.line].into_iter().chain(self.more.iter().copied())
    }

    /// The line that it is, unless it curves or turns.
    pub fn straight(&self) -> Option<crate::Line2> {
        (!self.line.is_arc() && self.more.is_empty()).then_some(self.line)
    }

    pub fn usual() -> [bool; 2] {
        [false, true]
    }

    fn is_straight(elbows: &[f64; 2]) -> bool {
        *elbows == [0.0; 2]
    }

    fn is_usual(bubbles: &[bool; 2]) -> bool {
        *bubbles == Self::usual()
    }
}

/// A plane to draw and measure from. It has no end, but is shown between two
/// points in plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct RefPlane {
    pub name: String,
    pub line: crate::Line2,
    /// The heights of the two ends of its line, if it is level or slopes along
    /// that. Across it, such a plane is level. Upright ones have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heights: Option<[f64; 2]>,
}

impl RefPlane {
    /// How high it is, if it is level.
    pub fn height(&self) -> Option<f64> {
        self.heights.filter(|[a, b]| a == b).map(|[a, _]| a)
    }
}

/// A view of the building cut along a line, looking to the left of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Section {
    pub name: String,
    pub line: crate::Line2,
    /// How far beyond the line it shows.
    pub depth: f64,
    /// Where each part of it starts along the line, and how far beyond that it
    /// cuts, if it is not all on the line.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub jogs: Vec<[f64; 2]>,
    /// The elevation or section that it enlarges part of, if it is a callout.
    /// Then it shows what that does, whatever its own line is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<crate::Side>,
    /// Where its mark is in plans, if it is an elevation, and the level that it
    /// was placed on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<crate::Point2>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<ElementId>,
    /// Whether it shows nothing of the building, and is only to draw on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub blank: bool,
    /// Whether it is one that can be on several sheets, and show types.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub legend: bool,
    /// Whether it shows all that the view it is of does, rather than part of
    /// it. Only the four elevations that there always are have copies so.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_copy: bool,
}

impl Shape {
    /// The name of an element that is known by one.
    pub fn name(&self) -> Option<&str> {
        match self {
            Self::Level(level) => Some(&level.name),
            Self::Grid(grid) => Some(&grid.name),
            Self::Section(section) => Some(&section.name),
            Self::Plane(plane) => Some(&plane.name),
            Self::Scope(scope) => Some(&scope.name),
            _ => None,
        }
    }

    fn name_mut(&mut self) -> Option<&mut String> {
        match self {
            Self::Level(level) => Some(&mut level.name),
            Self::Grid(grid) => Some(&mut grid.name),
            Self::Section(section) => Some(&mut section.name),
            Self::Plane(plane) => Some(&mut plane.name),
            Self::Scope(scope) => Some(&mut scope.name),
            _ => None,
        }
    }

    pub fn set_name(&mut self, name: &str) {
        if let Some(current) = self.name_mut() {
            *current = name.into();
        }
    }
}

/// A floor, ceiling or flat roof.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Slab {
    pub level: ElementId,
    /// Height above the level of a floor's top, or a ceiling's or roof's underside.
    pub offset: f64,
    pub loops: Vec<crate::Loop>,
    /// For a sloping roof, the angle of each edge of each loop in radians, or
    /// `None` for a gable. Empty if the whole thing is flat.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slopes: Vec<Vec<Option<f64>>>,
    /// How each edge curves, as [`crate::Line2::bulge`]. Empty if all are straight.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bulges: Vec<Vec<f64>>,
    /// For a roof shaped from the side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<crate::RoofProfile>,
    /// The wall that each edge of each loop follows. Empty if none do.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub walls: Vec<Vec<Option<crate::follow::EdgeWall>>>,
    #[serde(default, skip_serializing_if = "PatternPlace::is_usual")]
    pub pattern: PatternPlace,
    #[serde(default, skip_serializing_if = "crate::span::Span::is_usual")]
    pub span: crate::span::Span,
    /// The roof that this one stops at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joined: Option<ElementId>,
    /// How the eaves of a roof that slopes are cut.
    #[serde(default, skip_serializing_if = "crate::RafterCut::is_usual")]
    pub rafters: crate::RafterCut,
}

/// Where the pattern of a face starts from its middle, and how far that is
/// turned, in radians.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub(crate) struct PatternPlace {
    pub start: [f64; 2],
    pub turn: f64,
}

impl PatternPlace {
    fn is_usual(&self) -> bool {
        *self == Self::default()
    }
}

/// Size of a door or window, and of the hole it makes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) struct OpeningSize {
    pub width: f64,
    pub height: f64,
}

/// A door or window set into a wall.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Opening {
    pub host: ElementId,
    pub level: ElementId,
    /// Distance of its middle from the start of the host's location line.
    pub along: f64,
    /// Height of its underside above the level.
    pub sill: f64,
    /// It opens towards the host's exterior rather than its interior.
    pub opens_out: bool,
    /// Its hinge is at the end further from the start of the host.
    pub hinge_far: bool,
    /// Present exactly on plain openings. Doors and windows get theirs from
    /// their type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<OpeningSize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Level {
    pub name: String,
    pub elevation: f64,
    /// Whether its name is at the left and at the right of what it is seen in.
    #[serde(default = "Grid::usual", skip_serializing_if = "Grid::is_usual")]
    pub bubbles: [bool; 2],
    /// How far above it, in millimetres on paper, its name is at each side.
    #[serde(default, skip_serializing_if = "Grid::is_straight")]
    pub elbows: [f64; 2],
}

impl Level {
    pub fn new(name: String, elevation: f64) -> Self {
        Self {
            name,
            elevation,
            bubbles: Grid::usual(),
            elbows: [0.0; 2],
        }
    }
}

/// A point-placed instance of a loadable or in-place family.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Component {
    pub level: ElementId,
    pub offset: f64,
    pub position: Point2,
    /// Anticlockwise, in radians.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rotation: f64,
    /// Left and right are swapped, before any turn.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mirrored: bool,
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct GlobalParameter {
    pub name: String,
    pub data_type: DataType,
    pub value: Value,
    pub formula: Option<Formula>,
    /// What it is listed under, and where among the others there.
    #[serde(default = "other", skip_serializing_if = "is_other")]
    pub group: crate::ParameterGroup,
    #[serde(default)]
    pub order: u32,
    /// The length of a dimension that it says, rather than one of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reports: Option<Report>,
}

/// A length of a dimension.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) struct Report {
    pub dimension: ElementId,
    pub between: [crate::Reference; 2],
}

fn other() -> crate::ParameterGroup {
    crate::ParameterGroup::Other
}

fn is_other(group: &crate::ParameterGroup) -> bool {
    *group == crate::ParameterGroup::Other
}

/// Graphics of a category, or of one of its subcategories.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Style {
    pub category: Category,
    pub subcategory: Option<String>,
    pub built_in: bool,
    pub style: ObjectStyle,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) enum Record {
    Family(Family),
    Type(FamilyType),
    Instance(Instance),
    Parameter(UserParameter),
    Global(GlobalParameter),
    Material(crate::Material),
    Pattern(crate::Pattern),
    LinePattern(crate::OwnLinePattern),
    /// A phase filter of the project's own.
    PhaseFilter(crate::OwnPhaseFilter),
    Style(Style),
    Schedule(crate::Schedule),
    View(View),
    /// A way of dividing a building into areas, by its name.
    AreaScheme(String),
    ColorScheme(crate::ColorScheme),
    Template(crate::ViewTemplate),
    Filter(crate::ViewFilter),
    Sheet(crate::Sheet),
    Project(Box<crate::ProjectInfo>),
    Phase(crate::Phase),
    OptionSet(crate::OptionSet),
    DesignOption(crate::DesignOption),
    /// What copies of a group are copies of, by its name.
    GroupKind(String),
    Group(crate::Group),
    Assembly(crate::Assembly),
    System(crate::ServiceSystem),
    Circuit(crate::Circuit),
    Workset(crate::Workset),
    LoadCase(crate::LoadCase),
    Combination(crate::Combination),
    Load(crate::Load),
    Monitor(crate::Monitor),
    Upright(crate::Upright),
    /// What came with elements from another program, that several can share.
    Received(Box<crate::Kept>),
}

impl Record {
    pub fn as_schedule(&self) -> Option<&crate::Schedule> {
        match self {
            Self::Schedule(schedule) => Some(schedule),
            _ => None,
        }
    }
}

/// Stores a parameter table as a list of pairs, since JSON keys must be text.
/// Maps from one element to another, as lists of pairs in files.
pub(crate) mod id_pairs {
    use std::collections::BTreeMap;

    use serde::{Deserialize, Deserializer, Serializer};

    use super::ElementId;

    pub fn serialize<S: Serializer>(
        map: &BTreeMap<ElementId, ElementId>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(map)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<BTreeMap<ElementId, ElementId>, D::Error> {
        Ok(Vec::deserialize(deserializer)?.into_iter().collect())
    }
}

pub(crate) mod pairs {
    use serde::{Deserialize, Deserializer, Serializer};

    use super::Values;

    pub fn serialize<S: Serializer>(values: &Values, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(values)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Values, D::Error> {
        Ok(Vec::deserialize(deserializer)?.into_iter().collect())
    }
}
